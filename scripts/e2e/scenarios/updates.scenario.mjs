// SPEC-013 D8, D9, D11 on the real window: against a local update feed (PEER_SPEC_UPDATE_FEED on
// 127.0.0.1) that offers 99.0.0, Settings > About > Updates checks on request and shows the update
// and its notes; the title bar offers an Update button whose dialog has Later; Later hides the
// button while Settings still shows the update; the automatic-check switch turns off and on and
// keeps its state. The download is not exercised: the offered installer is a placeholder.

import { createServer } from "node:http";

import { StepFailure } from "../window.mjs";

export const name = "updates";
export const description =
  "Settings > About > Updates against a local feed: Check now finds 99.0.0, the title bar's Update button opens a dialog, Later hides the button but Settings still shows the update, the automatic-check switch turns off and on; light screenshots";

const VIEW = ".settings-view";
const VERSION = "99.0.0";
const NOTES = "Test notes";
const AUTOMATIC = `${VIEW} button[role=switch][aria-label="Check for updates automatically"]`;
const UPDATE_BUTTON = ".titlebar-content .toolbar-end button";
const DIALOG = "dialog.update-dialog";

let feed = null;

/** Serves `latest.json` for the app's testing override; the signature is a placeholder (no download happens). */
function startFeed() {
  return new Promise((resolveFeed, reject) => {
    const server = createServer((request, response) => {
      if (request.url !== "/latest.json") {
        response.writeHead(404).end();
        return;
      }
      const platform = { url: `${feedOrigin(server)}/peer-spec-setup.exe`, signature: "dW50cnVzdGVk" };
      response.writeHead(200, { "content-type": "application/json" });
      response.end(
        JSON.stringify({
          version: VERSION,
          notes: NOTES,
          pub_date: "2099-01-01T00:00:00Z",
          platforms: { "windows-x86_64": platform, "windows-x86_64-nsis": platform },
        }),
      );
    });
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => resolveFeed(server));
  });
}

const feedOrigin = (server) => `http://127.0.0.1:${String(server.address().port)}`;

/** The runner starts the app with the feed override, so the app never reaches a real update source. */
export async function launchEnvironment() {
  feed = await startFeed();
  return { PEER_SPEC_UPDATE_FEED: `${feedOrigin(feed)}/latest.json` };
}

/** The Update button of the title bar, or `null` while none shows. */
const updateButton = (window) =>
  window.evaluate(`(() => {
    const button = [...document.querySelectorAll(${JSON.stringify(UPDATE_BUTTON)})].find((candidate) => candidate.textContent.trim() === "Update");
    return button === undefined ? null : { label: button.textContent.trim(), disabled: button.disabled };
  })()`);

const switchState = (window) =>
  window.evaluate(`(() => {
    const control = document.querySelector(${JSON.stringify(AUTOMATIC)});
    return control === null ? null : { checked: control.getAttribute("aria-checked") === "true", disabled: control.disabled };
  })()`);

async function openAbout(window) {
  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("About", { role: "option" });
  await window.waitForText("Updates");
}

async function closeSettings(window) {
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}

export async function run(app) {
  const { window } = app;
  try {
    await window.waitForText("No projects", { timeout: 20_000 });
    await openAbout(window);
    // The override makes this build updatable, so Check now and the switch work.
    await window.waitUntil("Check now to be available", () =>
      window.evaluate(`(() => {
        const button = [...document.querySelectorAll(${JSON.stringify(`${VIEW} button`)})].find((candidate) => candidate.textContent.trim() === "Check now");
        return button !== undefined && button.getAttribute("aria-disabled") !== "true";
      })()`),
    );
    await window.screenshot("01-before-check");
    await window.clickByName("Check now", { role: "button" });
    await window.waitForText(`Peer Spec ${VERSION} is available.`, { timeout: 30_000 });
    await window.waitForName("Install and restart", { role: "button" });
    await window.screenshot("02-available-in-settings");
    await closeSettings(window);

    // The title bar offers the update, and its dialog names the version and the notes.
    await window.waitUntil("the Update button in the title bar", () => updateButton(window));
    await window.screenshot("03-title-bar-button");
    await window.clickByName("Update", { role: "button" });
    await window.waitForSelector(DIALOG);
    const dialog = await window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}).innerText`);
    if (!dialog.includes(`Peer Spec ${VERSION} is available`) || !dialog.includes(NOTES)) {
      throw new StepFailure(`The update dialog reads ${JSON.stringify(dialog)}; expected the version and the notes.`);
    }
    await window.screenshot("04-update-dialog");

    // Later closes the dialog and hides the button for this version.
    await window.clickByName("Later", { role: "button" });
    await window.waitUntil("the dialog to close", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) === null`));
    await window.waitUntil("the Update button to go", async () => (await updateButton(window)) === null);

    // Settings still shows the postponed update.
    await openAbout(window);
    await window.waitForText(`Peer Spec ${VERSION} is available.`);
    await window.waitForName("Install and restart", { role: "button" });

    // The automatic-check switch turns off and keeps that after Settings is reopened, then turns on.
    const switchReads = (expected) => async () => {
      const state = await switchState(window);
      return state !== null && state.checked === expected && !state.disabled;
    };
    await window.waitUntil("the automatic-check switch to be on and ready", switchReads(true));
    await window.click(AUTOMATIC);
    await window.waitUntil("the switch to read off", switchReads(false));
    await closeSettings(window);
    await openAbout(window);
    await window.waitUntil("the switch to still read off after Settings reopened", switchReads(false));
    await window.click(AUTOMATIC);
    await window.waitUntil("the switch to read on", switchReads(true));
    await window.screenshot("05-automatic-checks");
  } finally {
    feed?.close();
    feed = null;
  }
}
