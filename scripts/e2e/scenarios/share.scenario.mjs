// Sharing a specification from the host's side (SPEC-009 revision 2026-10-10, WP-D; SPEC-018
// REQ-112.1): Collaboration on, the Share split button and its arrow's menu (Nearby, Join with link…,
// Share this specification…), the Share dialog before and after the first share, the invite link and
// the title bar's avatar row. A second computer is not needed: nobody joins here (see share-join).

import { StepFailure } from "../window.mjs";
import { addFixtureProject, FIXTURE_SPECIFICATION, openFixtureDocument } from "./fixture-project.mjs";
import {
  assertTitleBarFits,
  enableCollaboration,
  inviteLink,
  openShareDialog,
  shareDialogName,
  sharingGroup,
} from "./collaboration-steps.mjs";

export const name = "share";
export const description =
  "enable Collaboration, open the Share split button's menu, open the Share dialog of a specification, share it, copy the invite link and check the title bar's avatar row at four widths";

/** Emulates a window of `width` x `height` CSS pixels. */
async function viewport(window, width, height) {
  await window.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
  await window.waitUntil(`the window to lay out at ${String(width)} px`, async () => (await window.evaluate("innerWidth")) === width);
}

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);

  // A single-user window shows no sharing at all.
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  if ((await sharingGroup(window)) !== null) throw new StepFailure("The title bar shows sharing controls while Collaboration is off.");

  await enableCollaboration(window, "Alex");
  await window.waitForName("Share", { role: "button" });
  await window.screenshot("01-share-button");

  // The arrow of the split button: the shares nearby (searched while it is open), then joining by
  // link and sharing this specification. Share this specification… opens the Share dialog.
  await window.clickByName("More sharing options", { role: "button" });
  const menu = await window.waitUntil("the sharing menu", () =>
    window.evaluate(`(() => {
      const items = [...document.querySelectorAll("[role=menu] [role=menuitem]")].map((item) => item.textContent);
      return items.length === 0 ? null : items;
    })()`),
  );
  if (!menu.some((item) => item.startsWith("Join with link…")) || !menu.some((item) => item.startsWith("Share this specification…"))) {
    throw new StepFailure(`The sharing menu lists ${JSON.stringify(menu)}.`);
  }
  await window.screenshot("01b-sharing-menu");
  await window.clickByName("Share this specification…", { role: "menuitem" });
  await window.waitForName(shareDialogName(FIXTURE_SPECIFICATION), { role: "dialog" });
  await window.press("Escape");
  await window.waitUntil("the Share dialog to close", () => window.evaluate(`document.querySelector("dialog.share-dialog") === null`));

  // Before the first share: the name, General access, Join mode, the two switches.
  await openShareDialog(window, FIXTURE_SPECIFICATION);
  await window.waitForText("Include existing discussions");
  const before = await window.evaluate(`({
    name: document.querySelector("dialog.share-dialog input[type=text]")?.value,
    start: [...document.querySelectorAll("dialog.share-dialog button")].some((button) => button.textContent === "Start sharing"),
    applyAutomatically: document.querySelector('dialog.share-dialog [role=switch][aria-label="Apply agent edits automatically"]')?.getAttribute("aria-checked"),
  })`);
  if (before.name !== "Alex" || !before.start || before.applyAutomatically !== "true") {
    throw new StepFailure(`The new-share form is wrong: ${JSON.stringify(before)}`);
  }
  await window.screenshot("02-share-dialog-new");

  await window.clickByName("Start sharing", { role: "button" });
  await window.waitForText("People with access", { timeout: 30_000 });
  await window.waitForName("Stop sharing", { role: "button" });
  await window.screenshot("03-share-dialog-shared");

  const link = await inviteLink(window);
  if (!link.startsWith("peerspec-invitation:")) throw new StepFailure(`The invite link looks wrong: ${link.slice(0, 40)}`);
  await window.screenshot("04-share-dialog-invite");
  await window.clickByName("Done", { role: "button" });
  await window.waitUntil("the Share dialog to close", () => window.evaluate(`document.querySelector("dialog.share-dialog") === null`));

  // Shared: the avatar row (the person, connected) next to the Share button.
  await window.waitUntil("the avatar row", async () => ((await sharingGroup(window))?.avatars.length ?? 0) >= 1);
  const group = await sharingGroup(window);
  if (!group.avatars[0].startsWith("Alex (you)")) throw new StepFailure(`The first avatar is ${JSON.stringify(group.avatars[0])}.`);
  await window.screenshot("05-toolbar-shared");

  // Narrow windows: the avatar row leaves first, then the Share label; the button stays (TitleBar.css).
  // The content column is the window width less the sidebar, about 310 px.
  for (const width of [1200, 1100, 1000, 900]) {
    await viewport(window, width, 800);
    const shown = await window.evaluate(`(() => {
      const group = document.querySelector(".toolbar-group-sharing");
      const visible = (selector) => { const element = group.querySelector(selector); return element !== null && element.checkVisibility(); };
      const bar = document.querySelector(".toolbar");
      return { avatars: visible(".avatar-row"), share: visible("button"), overflow: bar.scrollWidth > bar.clientWidth, excess: bar.scrollWidth - bar.clientWidth, parts: [...bar.children].map((part) => part.className.split(' ')[0] + ':' + Math.round(part.getBoundingClientRect().width)).join(' ') + ' bar:' + bar.clientWidth };
    })()`);
    // Wide enough, the avatar row is drawn: at the default window the whole group is shown.
    if (width === 1200 && !shown.avatars) throw new StepFailure("The avatar row is hidden at the default window width.");
    if (!shown.share) throw new StepFailure(`The Share button is hidden at ${String(width)} px.`);
    if (shown.overflow) throw new StepFailure(`The title bar overflows by ${String(shown.excess)} px (${shown.parts}) at ${String(width)} px.`);
    await assertTitleBarFits(window, `at ${String(width)} px`);
    await window.screenshot(`06-toolbar-${String(width)}`);
  }
  await window.send("Emulation.clearDeviceMetricsOverride");

  // The dialog again: the share is active with its people list, and Stop sharing asks first.
  await openShareDialog(window, FIXTURE_SPECIFICATION);
  await window.waitForText("People with access");
  await window.clickByName("Stop sharing", { role: "button" });
  await window.waitForText("Stop sharing for everyone?");
  await window.screenshot("07-stop-sharing-confirmation");
  await window.clickByName("Keep sharing", { role: "button" });
  await window.clickByName("Done", { role: "button" });
}
