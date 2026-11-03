// Open Settings with Ctrl+, and visit every section.

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";

export const name = "settings";
export const description = "open Settings with Ctrl+, and capture each section";

/** The section titles of Settings, in order (`SettingsView.tsx`). */
const PAGES = ["General", "Providers", "Models", "Agent", "Storage and diagnostics", "About"];

/** The outline style of the navigation list: `none` or `solid`. */
const navigationRing = `getComputedStyle(document.querySelector(".settings-nav .ps-list")).outlineStyle`;

/** The section list: one line per title, the list fills the column below the search field, the ring follows the input device. */
async function checkNavigation(window) {
  const layout = await window.evaluate(`(() => {
    const nav = document.querySelector(".settings-nav");
    const list = nav.querySelector(".ps-list");
    return {
      wrapped: [...nav.querySelectorAll(".settings-nav-title")].filter((title) => title.scrollWidth > title.clientWidth || title.getClientRects()[0].height > 28).map((title) => title.textContent),
      gap: Math.round(nav.getBoundingClientRect().bottom - list.getBoundingClientRect().bottom),
    };
  })()`);
  if (layout.wrapped.length > 0) throw new StepFailure(`Navigation titles wrap or truncate: ${layout.wrapped.join(", ")}`);
  if (layout.gap !== 0) throw new StepFailure(`The section list stops ${layout.gap}px short of the view bottom.`);
  // Ctrl+, focused the list by keyboard: a mouse click must not draw the ring, an arrow key does.
  await window.clickByName("Agent", { role: "option" });
  if ((await window.evaluate(navigationRing)) !== "none") throw new StepFailure("A mouse click drew a focus ring on the navigation.");
  await window.press("ArrowDown");
  if ((await window.evaluate(navigationRing)) !== "solid") throw new StepFailure("The keyboard focus ring is missing on the navigation.");
}

/** The Agent page holds the Specification changes pop-up (Review first, Apply directly, saved at once as the default of discussions without their own), the Instructions field and "Let others talk to my agent"; the default agent mode and the Access pop-up are gone. */
async function checkAgentPage(window) {
  const changes = 'select[aria-label="Specification changes"]';
  const read = () => window.evaluate(`document.querySelector(${JSON.stringify(changes)})?.selectedOptions[0]?.textContent.trim()`);
  await window.waitForSelector(changes);
  const options = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${changes} option`)})].map((option) => option.textContent.trim())`);
  if (JSON.stringify(options) !== JSON.stringify(["Review first", "Apply directly"])) {
    throw new StepFailure(`The Specification changes pop-up offers ${JSON.stringify(options)}.`);
  }
  await window.waitUntil("the Specification changes pop-up to read Review first", async () => (await read()) === "Review first");
  await window.waitForSelector('textarea[aria-label="Instructions"]');
  const page = await window.evaluate(`document.querySelector(".settings-page").innerText`);
  for (const expected of ["Let others talk to my agent"]) {
    if (!page.includes(expected)) throw new StepFailure(`The Agent page lacks ${JSON.stringify(expected)}.`);
  }
  for (const gone of ["Agent mode for new specifications", "Comment prompts"]) {
    if (page.includes(gone)) throw new StepFailure(`The Agent page still shows ${JSON.stringify(gone)}.`);
  }
  if ((await window.evaluate(`document.querySelector('select[aria-label="Access"]') !== null`)) === true) {
    throw new StepFailure("The Agent page still shows the Access pop-up.");
  }
  // The default is saved at once.
  for (const [label, value] of [["Apply directly", "apply_directly"], ["Review first", "review"]]) {
    await window.evaluate(`(() => { const select = document.querySelector(${JSON.stringify(changes)}); select.value = ${JSON.stringify(value)}; select.dispatchEvent(new Event("change", { bubbles: true })); })()`);
    await window.waitUntil(`the default to be ${label}`, async () => (await invoke(window, "default_specification_changes")) === value);
    await window.waitUntil(`the Specification changes pop-up to read ${label} after its write`, async () => (await read()) === label);
  }
}

/**
 * The loading forms drawn with the app's own classes, as a specimen: a command cannot be held back while a window waits for it (the
 * window's command bridge is frozen), so the bar of a pane that loads and a row that saves are placed in the page by hand and shown
 * once, in both appearances. Each is removed again.
 */
async function specimens(window) {
  await window.evaluate(`(() => {
    const host = document.createElement("div");
    host.id = "loading-specimens";
    host.style.cssText = "position: fixed; inset: 120px 80px auto auto; width: 320px; padding: 16px; background: var(--color-window); border: 1px solid var(--color-separator); border-radius: 8px; z-index: 9999; display: grid; gap: 14px; font-size: 13px";
    host.innerHTML = [
      '<div class="ps-loading-status" role="status" style="position: relative; margin: 0; padding: 12px"><span class="ps-loading-bar" data-placement="inline"></span>Loading extensions…</div>',
      '<div style="position: relative; height: 24px"><span class="ps-loading-bar"></span></div>',
      '<span class="settings-row-status"><span class="settings-row-saving">Saving…</span></span>',
      '<span class="ps-working-text">Cooking…</span>',
      '<span style="display: inline-flex; gap: 8px; align-items: center"><span class="ps-pulse-dot"></span>Working in a discussion</span>',
      '<progress class="ps-progress" max="100" value="40" aria-label="Download progress"></progress>',
    ].join("");
    document.body.append(host);
  })()`);
  // The bars appear after their delay of 300 ms.
  await window.waitUntil("the bars to appear", () => window.evaluate(`[...document.querySelectorAll("#loading-specimens .ps-loading-bar")].every((bar) => getComputedStyle(bar).opacity === "1")`));
  await window.screenshot("loading-specimens");
  await window.evaluate(`document.getElementById("loading-specimens").remove()`);
}

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await checkNavigation(window);
  for (const [index, page] of PAGES.entries()) {
    await window.clickByName(page, { role: "option" });
    await window.waitUntil(`the Settings header to read ${JSON.stringify(page)}`, () =>
      window.evaluate(`document.querySelector(".settings-header h2")?.textContent === ${JSON.stringify(page)}`),
    );
    if (page === "Models") {
      await window.waitUntil("auxiliary default models to follow Discussions", () =>
        window.evaluate(`["Prompt refiner", "Diagram repair"].every((label) => {
          const model = document.querySelector('select[aria-label="' + label + ' model"]');
          const reasoning = document.querySelector('select[aria-label="' + label + ' reasoning"]');
          return model?.options[0]?.textContent === "Same as Discussions" && model.value === "inherit" && reasoning?.disabled;
        })`),
      );
    }
    if (page === "Agent") await checkAgentPage(window);
    const slug = page.toLowerCase().replaceAll(" ", "-");
    await window.screenshot(`${String(index + 1).padStart(2, "0")}-${slug}`);
    if (page === "General") await specimens(window);
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}
