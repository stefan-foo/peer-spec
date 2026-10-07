// Open Settings with Ctrl+, and visit every page.

export const name = "settings";
export const description = "open Settings with Ctrl+, and capture each page";

/** The navigation titles of the Settings pages, in order (`SettingsDialog.tsx`). */
const PAGES = ["General", "Agent", "Agent edits", "Agent safety", "Prompts", "Storage and diagnostics", "About"];

export async function run(app) {
  const { window } = app;
  await window.waitForText("No projects", { timeout: 20_000 });
  await window.press(",", { ctrl: true });
  await window.waitForSelector("dialog.settings-dialog");
  for (const [index, page] of PAGES.entries()) {
    await window.clickByName(page, { role: "option" });
    await window.waitUntil(`the Settings header to read ${JSON.stringify(page)}`, () =>
      window.evaluate(`document.querySelector(".settings-header h2")?.textContent === ${JSON.stringify(page)}`),
    );
    const slug = page.toLowerCase().replaceAll(" ", "-");
    await window.screenshot(`${String(index + 1).padStart(2, "0")}-${slug}`);
  }
  await window.press("Escape");
  await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector("dialog.settings-dialog") === null`));
}
