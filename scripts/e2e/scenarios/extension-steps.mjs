// Steps shared by the extension scenarios: the Settings >
// Extensions page, and the one `choose_plugin_package` request the page answers instead of the native file dialog.

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { parseManifest } from "../../../sdk/plugins/package.mjs";
import { REPOSITORY } from "../app.mjs";

import { StepFailure } from "../window.mjs";

export const DIALOG = "dialog[open]";
export const VIEW = ".settings-view";
export const PAGE = `${VIEW} .settings-page-scroll[aria-label="Extensions"]`;
export const VIEWER_FRAME = "iframe.plugin-viewer-frame";

/**
 * Makes the page's file dialog answer `archive`. The interface locks `window.__TAURI_INTERNALS__`
 * (its `invoke` cannot be replaced) and CDP request interception does not see the host's `ipc`
 * scheme, so the page's `fetch` answers the one `choose_plugin_package` request itself, in the
 * shape the host does (JSON with the `Tauri-Response: ok` header); every other command goes on.
 */
/** The on/off switch of the extension row `row` (a selector) for the extension named `name`, while it is off. */
export function switchSelector(row, name) {
  return `${row} button[role="switch"][aria-label="Turn on ${name}"]`;
}

/** The file produced by an add-on’s packager and the version its install dialog should show. */
export function addonPackage(folder) {
  const manifest = parseManifest(readFileSync(join(REPOSITORY, "addons", folder, "plugin.toml"), "utf8")).top;
  const version = manifest.get("version");
  return { version, archive: join(REPOSITORY, ".build", "addons", `${manifest.get("id")}-${version}.zip`) };
}

/** Runs the Node packaging script and `args` (its path first); a failure is a step failure named `label`. */
export function runPackager(args, label) {
  const result = spawnSync(process.execPath, args, { encoding: "utf8" });
  if (result.status !== 0) throw new StepFailure(`${label} failed: ${result.stdout.trim()} ${result.stderr.trim()}`);
}

export function answerPackageDialog(window, archive) {
  return window.evaluate(`(() => {
    const real = window.fetch.bind(window);
    window.fetch = (input, init) => {
      const url = typeof input === "string" ? input : input.url;
      if (url.endsWith("/choose_plugin_package")) {
        return Promise.resolve(new Response(JSON.stringify(${JSON.stringify(archive)}), {
          headers: { "Content-Type": "application/json", "Tauri-Response": "ok" },
        }));
      }
      return real(input, init);
    };
  })()`);
}

export async function openExtensions(window) {
  await window.focusApplicationPage();
  await window.press(",", { ctrl: true });
  await window.waitForSelector(VIEW);
  await window.clickByName("Extensions", { role: "option" });
  await window.waitForSelector(PAGE);
}

export async function closeSettings(window) {
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(${JSON.stringify(VIEW)}) === null`));
}
