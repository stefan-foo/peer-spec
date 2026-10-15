// Steps on sharing that the collaboration scenarios share: turning Collaboration on, choosing the
// person's name, and driving the Share dialog.

import { StepFailure } from "../window.mjs";
import { setMessageMode } from "./fixture-project.mjs";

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

/** Sets the pop-up (native select) named `label` inside `scope` to `value`. */
export async function choose(window, scope, label, value) {
  // The composer's mode is its agent tag (chip, "@ Agent", Ask / Edit), not a native select.
  if (label === "Message mode") return setMessageMode(window, scope, value);
  const done = await window.evaluate(`(() => {
    const select = document.querySelector(${JSON.stringify(`${scope} select[aria-label=${JSON.stringify(label)}]`)});
    if (select === null) return false;
    select.value = ${JSON.stringify(value)};
    select.dispatchEvent(new Event("change", { bubbles: true }));
    return true;
  })()`);
  if (!done) throw new StepFailure(`No pop-up named ${JSON.stringify(label)} in ${scope}.`);
}

/** The title bar's sharing group as the user sees it: the avatars (tooltips) and the button labels. */
export function sharingGroup(window) {
  return window.evaluate(`(() => {
    const group = document.querySelector(".toolbar-group-sharing");
    if (group === null) return null;
    return {
      avatars: [...group.querySelectorAll(".avatar")].map((avatar) => avatar.getAttribute("title")),
      buttons: [...group.querySelectorAll("button")].map((button) => button.getAttribute("aria-label") ?? button.textContent),
      sharedBy: group.querySelector(".shared-by")?.textContent ?? null,
      link: group.querySelector(".shared-by")?.dataset.link ?? null,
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
