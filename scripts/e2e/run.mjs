// Runs end-to-end scenarios against the real debug app: node scripts/e2e/run.mjs [scenario...]
// Without arguments every scenario in scenarios/ runs except opt-in ones (`explicitOnly`). Screenshots and the app log of each go to
// .build/e2e/<scenario>/. Exits with 1 when any scenario fails.

import { readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

import { REPOSITORY, launchApp } from "./app.mjs";
import { knownConsoleError } from "./known-console-errors.mjs";

const SCENARIO_DIRECTORY = join(REPOSITORY, "scripts", "e2e", "scenarios");
const OUTPUT_DIRECTORY = join(REPOSITORY, ".build", "e2e");

async function loadScenarios() {
  const scenarios = new Map();
  for (const file of readdirSync(SCENARIO_DIRECTORY).filter((name) => name.endsWith(".scenario.mjs")).sort()) {
    const scenario = await import(pathToFileURL(join(SCENARIO_DIRECTORY, file)).href);
    scenarios.set(scenario.name, scenario);
  }
  return scenarios;
}

/**
 * Runs one scenario in its own app launch; returns the failure messages (empty when it passed). A
 * scenario that exports `productionPainting = true` runs with the window painting as in production
 * (`launchApp`). A scenario's `expectedConsoleErrors` (`{ pattern, reason }` entries) explain the
 * console errors it causes on purpose, for that scenario only.
 */
async function runScenario(scenario) {
  const explain = (error) =>
    knownConsoleError(error) ?? scenario.expectedConsoleErrors?.find((expected) => expected.pattern.test(error));
  const output = join(OUTPUT_DIRECTORY, scenario.name);
  rmSync(output, { recursive: true, force: true });
  const failures = [];
  let app = null;
  try {
    app = await launchApp(scenario.name, output, { productionPainting: scenario.productionPainting === true });
    await scenario.run(app);
  } catch (error) {
    failures.push(error.stack ?? String(error));
  }
  if (app !== null) {
    const errors = app.consoleErrors;
    for (const error of errors.filter((candidate) => explain(candidate) !== undefined)) {
      console.log(`    known console error (${explain(error).reason}): ${error.slice(0, 160)}…`);
    }
    const unexpected = errors.filter((candidate) => explain(candidate) === undefined);
    if (unexpected.length > 0) failures.push(`Console errors:\n  ${unexpected.join("\n  ")}`);
    try {
      await app.quit();
    } catch (error) {
      failures.push(error.message);
    }
    // A failed run keeps its data directory and fixture project for inspection.
    if (failures.length === 0) {
      try {
        app.removeRunDirectory();
      } catch (error) {
        // A process of the exited app (a CEF helper, the fake provider) can still hold a file for
        // a moment; the leftover directory is disposable and does not fail the scenario.
        console.log(`    could not remove the run directory ${app.runDirectory}: ${error.message}`);
      }
    } else {
      failures.push(`Run directory kept: ${app.runDirectory}`);
    }
  }
  return { output, failures };
}

const scenarios = await loadScenarios();
const requested = process.argv.slice(2);
const unknown = requested.filter((name) => !scenarios.has(name));
if (unknown.length > 0) {
  console.error(`Unknown scenario: ${unknown.join(", ")}. Known: ${[...scenarios.keys()].join(", ")}.`);
  process.exit(2);
}

let failed = 0;
// A scenario that exports `explicitOnly = true` (real provider calls) runs only when named.
const selected = requested.length > 0 ? requested : [...scenarios.keys()].filter((name) => scenarios.get(name).explicitOnly !== true);
for (const name of selected) {
  const scenario = scenarios.get(name);
  console.log(`--> ${name}: ${scenario.description}`);
  const { output, failures } = await runScenario(scenario);
  if (failures.length === 0) {
    console.log(`    passed; screenshots in ${output}`);
  } else {
    failed += 1;
    console.log(`    FAILED (output in ${output})`);
    for (const failure of failures) console.log(`    ${failure.replaceAll("\n", "\n    ")}`);
  }
}
process.exit(failed === 0 ? 0 : 1);
