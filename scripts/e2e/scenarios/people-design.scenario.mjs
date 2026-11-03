// SPEC-024 T4.6 (REQ-188, REQ-178.5; SCN-580, SCN-571 as reduced by D60, SCN-491, SCN-485), two apps: a
// guest admitted as a Viewer sees Design mode disabled with the reason; promoted to Commenter, the guest
// enters design mode with no Undo, Redo or Version history and Tweaks disabled with "Not available for
// guests", sees the project's stylesheet outside the specification listed as blocked "not shared", and
// sends a design request to Chat whose place and picture reach the host. See people-steps.mjs.

import { StepFailure } from "../window.mjs";
import { admitRequest, choose, openShareDialog, shareDialogName } from "./collaboration-steps.mjs";
import { invoke } from "./fake-provider.mjs";
import { chooseDocument } from "./documents-steps.mjs";
import { FIXTURE_SPECIFICATION, setRecipient } from "./fixture-project.mjs";
import {
  CHECKOUT,
  DESIGN_BAR,
  DESIGN_BUTTON,
  DESIGN_FRAME,
  DIALOG,
  clickDialogField,
  SELECT,
  POINT_TOOL,
  blockedList,
  dialogState,
  enterDesignMode,
  installDesignFixture,
  installSelectFixture,
  pickElement,
} from "./design-steps.mjs";
import { THREAD_FRAME, must, openDiscussion, shots, showDiscussions, transcriptShows, withPeopleSession } from "./people-steps.mjs";

export const name = "people-design";
export const description =
  "two apps: Design mode disabled for a Viewer; a Commenter guest has no Undo, Redo or Version history, Tweaks off, the project stylesheet blocked \"not shared\", and sends a design request whose place and picture reach the host";

const REQUEST_WORDS = "Make the pay button bigger";
const MAIN_BUTTON = `${DESIGN_BUTTON} .ps-button:not([aria-label])`;

/** The Design mode button's label, whether it is disabled, and its tooltip. */
const designButton = (window) =>
  window.evaluate(`(() => {
    const button = document.querySelector(${JSON.stringify(MAIN_BUTTON)});
    return button === null ? null : { text: button.textContent.trim(), disabled: button.disabled, title: button.title };
  })()`);

/**
 * Opens `path` of the shown specification through the Documents pop-up (a guest's joined specification
 * is already shown, so its navigator row is not clicked) and waits for the design's frame.
 */
async function openShownDesign(window, path) {
  await chooseDocument(window, path);
  await window.waitForSelector(DESIGN_FRAME, { timeout: 30_000 });
}

/** Leaves design mode with Done when it is on. */
async function leaveDesignMode(window) {
  if ((await designButton(window))?.text !== "Done") return;
  await window.click(MAIN_BUTTON);
  await window.waitUntil("design mode to end", async () => (await designButton(window))?.text === "Design");
}

/** The own-change controls of the design bar as a guest sees them (Tweaks' tooltip read while hovered). */
async function ownChangeControls(window) {
  const tweaks = `${DESIGN_BAR} button[aria-label="Tweaks"]`;
  const box = await window.evaluate(`(() => {
    const rect = document.querySelector(${JSON.stringify(tweaks)})?.getBoundingClientRect();
    return rect === undefined ? null : { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
  })()`);
  if (box === null) throw new StepFailure("The design bar has no Tweaks button.");
  await window.hoverAt(box.x, box.y);
  const tooltip = await window
    .waitUntil("Tweaks' tooltip", () =>
      window.evaluate(`(() => {
        const ids = document.querySelector(${JSON.stringify(tweaks)}).getAttribute("aria-describedby");
        const text = (ids ?? "").split(" ").map((id) => document.getElementById(id)?.textContent ?? "").join(" ").trim();
        return text === "" ? null : text;
      })()`),
    { timeout: 5_000 })
    .catch(() => null);
  return window.evaluate(`(() => ({
    tweaksDisabled: document.querySelector(${JSON.stringify(tweaks)}).disabled,
    tweaksTooltip: ${JSON.stringify(tooltip)},
    undo: document.querySelector(${JSON.stringify(`${DESIGN_BAR} button[aria-label="Undo"]`)}) !== null,
    redo: document.querySelector(${JSON.stringify(`${DESIGN_BAR} button[aria-label="Redo"]`)}) !== null,
  }))()`);
}

/** The labels of the Design mode button's menu, closing it again. */
async function designMenu(window) {
  await window.click(`${DESIGN_BUTTON} button[aria-label="More design actions"]`);
  await window.waitForSelector('[role="menu"]');
  const labels = await window.evaluate(`[...document.querySelectorAll('[role="menu"] .ps-menu-label')].map((label) => label.textContent)`);
  await window.press("Escape");
  await window.waitUntil("the menu to close", () => window.evaluate(`document.querySelector('[role="menu"]') === null`));
  return labels;
}

export async function run(app) {
  installDesignFixture(app.projectDirectory);
  installSelectFixture(app.projectDirectory);
  await withPeopleSession(
    app,
    name,
    async ({ host, guest, specification, part, note }) => {
      await admitRequest(host, guest, "Anna", "viewer");
      await guest.clickByName("Requirements", { role: "tab" });
      await guest.waitForSelector('.document-bar button[aria-label="View"]', { timeout: 20_000 });
      await showDiscussions(host);
      await showDiscussions(guest);

      await part("SCN-580 a Viewer sees Design mode disabled with the reason", async () => {
        await openShownDesign(guest, CHECKOUT);
        const button = await guest.waitUntil("the Design mode button", () => designButton(guest), { timeout: 20_000 });
        must(button.text === "Design" && button.disabled && button.title === "Viewers read discussions",
          `The Viewer's Design mode button reads ${JSON.stringify(button)}; expected it disabled with "Viewers read discussions".`);
        await shots(guest, "guest-01-viewer-design-disabled");
      });

      await part("the host makes the guest a Commenter", async () => {
        await openShareDialog(host, FIXTURE_SPECIFICATION);
        const dialog = `dialog[aria-label=${JSON.stringify(shareDialogName(FIXTURE_SPECIFICATION))}], dialog`;
        await choose(host, dialog, "Role of Anna", "commenter");
        // Done is disabled while the role change is applied: a click before that is lost and the open dialog keeps the panel inert.
        await host.waitUntil("Done to be enabled", () =>
          host.evaluate(`[...document.querySelectorAll("dialog button")].some((button) => button.textContent === "Done" && !button.disabled)`));
        await host.clickByName("Done", { role: "button" });
        await host.waitUntil("the Share dialog to close", () => host.evaluate(`document.querySelector("dialog[open]") === null`));
        await guest.waitUntil("Design mode to be enabled for the Commenter", async () => (await designButton(guest))?.disabled === false, { timeout: 60_000 });
      });

      await part("SCN-571 (D60) a guest in design mode has no Undo, Redo or Version history and Tweaks says why it is off", async () => {
        await enterDesignMode(guest);
        const controls = await ownChangeControls(guest);
        must(!controls.undo && !controls.redo, `The guest's design bar shows ${JSON.stringify(controls)}; expected no Undo and no Redo.`);
        must(controls.tweaksDisabled && controls.tweaksTooltip === "Not available for guests",
          `The guest's Tweaks reads ${JSON.stringify(controls)}; expected it disabled with "Not available for guests".`);
        const menu = await designMenu(guest);
        must(!menu.some((label) => label.startsWith("Version history")), `The guest's design menu lists ${JSON.stringify(menu)}; expected no Version history.`);
        await shots(guest, "guest-02-design-mode");
      });

      await part("SCN-491 a stylesheet outside the shared specification is blocked \"not shared\"", async () => {
        const blocked = await guest.waitUntil("the blocked requests to be counted", async () => {
          const entries = await blockedList(guest).catch(() => null);
          return entries?.some((entry) => entry.url.includes("brand/tokens.css")) ? entries : null;
        }, { timeout: 20_000 });
        const tokens = blocked.find((entry) => entry.url.includes("brand/tokens.css"));
        must(tokens.reason === "Not shared with you", `The project's stylesheet is listed as ${JSON.stringify(tokens)}; expected the reason "Not shared with you".`);
        note(`blocked on the guest: ${JSON.stringify(blocked)}`);
      });

      await part("SCN-485 / SCN-580 a Commenter guest sends a design request to Chat; the host sees its place and picture", async () => {
        await leaveDesignMode(guest);
        await openShownDesign(guest, SELECT);
        if ((await guest.evaluate(`document.querySelector(${JSON.stringify(POINT_TOOL)})?.getAttribute("aria-pressed")`)) !== "true") await enterDesignMode(guest);
        await pickElement(guest, "#pay", "the dialog on the pay button", async () => (await dialogState(guest))?.quote.includes("Button “Pay”") ?? false);
        await setRecipient(guest, DIALOG, "chat");
        await clickDialogField(guest);
        await guest.type(REQUEST_WORDS);
        await guest.screenshot("guest-03-request");
        await guest.press("Enter");
        await guest.waitUntil("the request to post", () => guest.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`), { timeout: 30_000 });

        const summary = await host.waitUntil("the guest's design discussion on the host", async () => {
          const page = await invoke(host, "discussion_summaries", { specification_id: specification.id, scope: null, filter: "All", sort: "NewestCreated", cursor: null });
          return page.items.find((item) => item.design_request?.places === 1) ?? null;
        }, { timeout: 60_000 });
        const message = (await invoke(host, "message_page", { conversation_id: summary.id, after: 0 })).messages[0];
        must(JSON.stringify(message).includes(REQUEST_WORDS), `The host's first message does not hold the guest's words: ${JSON.stringify(message)}.`);
        // The screen picture and the place's close-up (a point carries its component's close-up).
        const screen = message.design_pictures.find((picture) => picture.place === null);
        const closeUp = message.design_pictures.find((picture) => picture.place === 1);
        must(message.design_pictures.length === 2 && screen !== undefined && closeUp !== undefined && message.design_pictures.every((picture) => "Attached" in picture.content),
          `The host's message pictures are ${JSON.stringify(message.design_pictures)}; expected the guest's screen picture and its place's close-up.`);
        const attachment = message.attachments.find((item) => item.id === message.design_pictures[0].content.Attached.attachment_id);
        must(attachment !== undefined && attachment.width !== null, `The picture's attachment on the host is ${JSON.stringify(attachment)}.`);
        note(`host received ${attachment.name} ${String(attachment.width)} x ${String(attachment.height)} ${attachment.media_type}`);

        await openDiscussion(host, REQUEST_WORDS, 30_000);
        await transcriptShows(host, REQUEST_WORDS);
        await host.waitUntil("the guest's picture in the host's transcript", () =>
          host.evaluateInFrame(THREAD_FRAME, `(() => {
            const image = document.querySelector('[title="Picture of ${SELECT}"] img');
            return image !== null && image.complete && image.naturalWidth > 0;
          })()`),
        { timeout: 30_000 });
        await shots(host, "host-01-guest-design-request");
        await openDiscussion(guest, REQUEST_WORDS, 30_000);
        await shots(guest, "guest-04-sent-request");
      });
    },
    { admit: false },
  );
}
