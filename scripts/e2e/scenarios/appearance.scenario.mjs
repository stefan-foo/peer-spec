// The reader in the Light and Dark appearance, chosen in Settings > General.

import { addFixtureProject, openFixtureDocument } from "./fixture-project.mjs";

export const name = "appearance";
export const description = "read the fixture requirements in the light and dark appearance";

export async function run(app) {
  const { window } = app;
  await addFixtureProject(app);
  await openFixtureDocument(window, "requirements.md", "E2E-001 Reading fixture");
  for (const appearance of ["Light", "Dark"]) {
    await window.press(",", { ctrl: true });
    await window.waitForSelector("dialog.settings-dialog");
    await window.clickByName("General", { role: "option" });
    await window.clickByName(appearance, { role: "radio" });
    const theme = appearance.toLowerCase();
    await window.waitUntil(`the window theme to be ${theme}`, () =>
      window.evaluate(`document.documentElement.dataset.theme === ${JSON.stringify(theme)}`),
    );
    await window.screenshot(`settings-${theme}`);
    await window.press("Escape");
    await window.waitUntil("Settings to close", () => window.evaluate(`document.querySelector("dialog.settings-dialog") === null`));
    await window.screenshot(`reader-${theme}`);
  }
}
