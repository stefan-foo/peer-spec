// SPEC-024 T2.5 (SCN-486, REQ-189.1): a design script posts a forged pick whose offset is not a start tag of the
// design; the core refuses it and nothing is selected: no dialog opens and no selection is outlined. A real
// click on a real element still selects it afterwards.

import { StepFailure } from "../window.mjs";
import { addFixtureProject } from "./fixture-project.mjs";
import { DIALOG, enterDesignMode, installSelectFixture, openDesign, pickElement } from "./design-steps.mjs";

export const name = "design-forged-mark";
export const description = "a forged pick from a design script with an offset that is not a start tag selects nothing; a real click still selects";

const FORGED = "designs/forged.html";

export async function run(app) {
  const { window } = app;
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  await openDesign(window, FORGED);
  await enterDesignMode(window);
  // The script forges every 400 ms; wait through several.
  await new Promise((resolve) => setTimeout(resolve, 2_500));
  const state = await window.evaluate(`({
    dialog: document.querySelector(${JSON.stringify(DIALOG)}) !== null,
    selection: document.querySelector('.design-mark[data-kind="selection"]') !== null,
  })`);
  if (state.dialog || state.selection) throw new StepFailure(`A forged pick selected something: ${JSON.stringify(state)}.`);
  await window.screenshot("01-forged");
  await pickElement(window, "#real", "the dialog on the real button", () => window.evaluate(`document.querySelector(${JSON.stringify(DIALOG)}) !== null`));
  await window.screenshot("02-real");
}
