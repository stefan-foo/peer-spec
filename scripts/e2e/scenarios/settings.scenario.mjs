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

/** SPEC-035 D1, D2, D11, A3: the Agent page holds the Access pop-up (three levels, saved at once as the seed of new discussions, Full access allowed here), the Instructions field and "Let others talk to my agent"; the default agent mode is gone. */
async function checkAgentPage(window) {
  const access = 'select[aria-label="Access"]';
  const read = () => window.evaluate(`document.querySelector(${JSON.stringify(access)})?.selectedOptions[0]?.textContent.trim()`);
  await window.waitForSelector(access);
  const options = await window.evaluate(`[...document.querySelectorAll(${JSON.stringify(`${access} option`)})].map((option) => option.textContent.trim())`);
  if (JSON.stringify(options) !== JSON.stringify(["Review changes", "Edit automatically", "Full access"])) {
    throw new StepFailure(`The Access pop-up offers ${JSON.stringify(options)}.`);
  }
  await window.waitUntil("the Access pop-up to read Review changes", async () => (await read()) === "Review changes");
  await window.waitForSelector('textarea[aria-label="Instructions"]');
  const page = await window.evaluate(`document.querySelector(".settings-page").innerText`);
  for (const expected of ["Let others talk to my agent"]) {
    if (!page.includes(expected)) throw new StepFailure(`The Agent page lacks ${JSON.stringify(expected)}.`);
  }
  for (const gone of ["Agent mode for new specifications", "Comment prompts"]) {
    if (page.includes(gone)) throw new StepFailure(`The Agent page still shows ${JSON.stringify(gone)}.`);
  }
  // Full access is chosen here and nowhere else starts new discussions with it; the seed is saved at once.
  for (const [label, value] of [["Full access", "full_access"], ["Review changes", "review_changes"]]) {
    await window.evaluate(`(() => { const select = document.querySelector(${JSON.stringify(access)}); select.value = ${JSON.stringify(value)}; select.dispatchEvent(new Event("change", { bubbles: true })); })()`);
    await window.waitUntil(`the seed to be ${label}`, async () => (await invoke(window, "access_seed")) === value);
    await window.waitUntil(`the Access pop-up to read ${label} after its write`, async () => (await read()) === label);
  }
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
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector(".settings-view") === null`));
}
