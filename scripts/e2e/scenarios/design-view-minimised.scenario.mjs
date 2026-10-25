// SPEC-024 T1.3/T1.5: a design shown in a minimised window is not reloaded by the load backstop.
// Timers and painting of a hidden frame are throttled, which is why the backstop counts `load`
// events instead of using a timer; this step proves no false reload happens while the window is
// minimised for 30 s. It runs with production painting (`PEER_SPEC_E2E_PRODUCTION_PAINTING=1`), the
// debug host's always-visible switches off, so the window really is hidden.

import { StepFailure } from "../window.mjs";
import { addFixtureProject } from "./fixture-project.mjs";
import {
  blockedControlText,
  DESIGN_BAR,
  DESIGN_BUTTON,
  DESIGN_FRAME,
  installDesignFixture,
  openDesign,
  waitForDesignScript,
} from "./design-steps.mjs";

export const name = "design-view-minimised";
export const description =
  "with the window minimised for 30 s a design is not reloaded (same view, no navigation listed); production painting";
export const productionPainting = true;

const MINIMISED_MILLISECONDS = 30_000;

export async function run(app) {
  const { window } = app;
  installDesignFixture(app.projectDirectory);
  await addFixtureProject(app);
  await openDesign(window);
  await waitForDesignScript(window);
  await window.click(`${DESIGN_BUTTON} > .ps-button`);
  await window.waitForSelector(DESIGN_BAR);
  await window.waitUntil("the blocked requests to be counted", async () => (await blockedControlText(window)) !== null, { timeout: 15_000 });
  const frameSource = () => window.evaluate(`document.querySelector(${JSON.stringify(DESIGN_FRAME)}).src`);
  const before = { source: await frameSource(), blocked: await blockedControlText(window) };

  const { windowId } = await window.send("Browser.getWindowForTarget");
  await app.connection.send("Browser.setWindowBounds", { windowId, bounds: { windowState: "minimized" } });
  await new Promise((resolve) => setTimeout(resolve, MINIMISED_MILLISECONDS));
  await app.connection.send("Browser.setWindowBounds", { windowId, bounds: { windowState: "normal" } });
  await window.waitUntil("the window to be visible again", () => window.evaluate(`document.visibilityState === "visible"`), { timeout: 20_000 });
  // Give a late reload time to show.
  await new Promise((resolve) => setTimeout(resolve, 3_000));
  const after = { source: await frameSource(), blocked: await blockedControlText(window) };
  if (after.source !== before.source) {
    throw new StepFailure(`The design was reloaded while the window was minimised: ${before.source} became ${after.source}.`);
  }
  if (after.blocked !== before.blocked) {
    throw new StepFailure(`The blocked requests changed while the window was minimised: ${before.blocked} became ${after.blocked}.`);
  }
  await window.screenshot("01-after-minimised");
}
