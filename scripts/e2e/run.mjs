// Runs end-to-end scenarios against the real debug app: node scripts/e2e/run.mjs [--jobs N] [scenario...]
// Without scenario names every scenario in scenarios/ runs except opt-in ones (`explicitOnly`). Each
// scenario runs in its own Node process (`--single`) and app launch; up to N (default 1) run at once.
// A scenario that exports `exclusive = true` (it uses the system clipboard or the OS window state) or
// `productionPainting = true` runs alone, after the others. Screenshots and the app log of each go to
// .build/e2e/<scenario>/. Exits with 1 when any scenario fails.

import { spawn } from "node:child_process";
import { readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { REPOSITORY, launchApp } from "./app.mjs";
import { knownConsoleError } from "./known-console-errors.mjs";

const SCENARIO_DIRECTORY = join(REPOSITORY, "scripts", "e2e", "scenarios");
const OUTPUT_DIRECTORY = join(REPOSITORY, ".build", "e2e");
const DEFAULT_JOBS = 1;

// Discovery needs only filenames. An explicit run (including a worker) imports its own scenarios.
const scenarioSuffix = ".scenario.mjs";
const scenarioNames = readdirSync(SCENARIO_DIRECTORY)
  .filter((file) => file.endsWith(scenarioSuffix))
  .map((file) => file.slice(0, -scenarioSuffix.length))
  .sort();

async function loadScenario(name) {
  const file = join(SCENARIO_DIRECTORY, name + scenarioSuffix);
  const scenario = await import(pathToFileURL(file).href);
  if (scenario.name !== name) throw new Error(`Scenario '${file}' must export the name '${name}'.`);
  return scenario;
}

/**
 * Runs one scenario in its own app launch; returns the failure messages (empty when it passed). A
 * scenario that exports `productionPainting = true` runs with the window painting as in production
 * (`launchApp`). A scenario that exports `launchEnvironment` (an async function) gets the variables
 * it returns in the app's environment. A scenario's `expectedConsoleErrors` (`{ pattern, reason }`
 * entries) explain the console errors it causes on purpose, for that scenario only.
 */
async function runScenario(scenario) {
  const explain = (error) =>
    knownConsoleError(error) ?? scenario.expectedConsoleErrors?.find((expected) => expected.pattern.test(error));
  const output = join(OUTPUT_DIRECTORY, scenario.name);
  rmSync(output, { recursive: true, force: true });
  const failures = [];
  let app = null;
  try {
    const environment = (await scenario.launchEnvironment?.()) ?? {};
    app = await launchApp(scenario.name, output, { productionPainting: scenario.productionPainting === true, environment });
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

/** Runs one scenario in this process and exits with its result (the child side of the runner). */
async function runSingle(scenario) {
  const { output, failures } = await runScenario(scenario);
  if (failures.length === 0) {
    console.log(`    passed; screenshots in ${output}`);
  } else {
    console.log(`    FAILED (output in ${output})`);
    for (const failure of failures) console.log(`    ${failure.replaceAll("\n", "\n    ")}`);
  }
  process.exit(failures.length === 0 ? 0 : 1);
}

/**
 * Runs `name` in a child process and resolves with its result, printing its whole output at once so
 * the logs of scenarios running side by side do not interleave.
 */
function runChild(name, description) {
  const started = Date.now();
  return new Promise((resolveRun) => {
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), "--single", name], {
      cwd: REPOSITORY,
      stdio: ["ignore", "pipe", "pipe"],
    });
    const chunks = [];
    child.stdout.on("data", (chunk) => chunks.push(chunk));
    child.stderr.on("data", (chunk) => chunks.push(chunk));
    child.on("close", (code) => {
      const seconds = Math.round((Date.now() - started) / 1000);
      const passed = code === 0;
      const text = Buffer.concat(chunks)
        .toString("utf8")
        .split("\n")
        // Node's notice for `node:sqlite`, printed by every child that loads a scenario using it.
        .filter((line) => !/ExperimentalWarning: SQLite|--trace-warnings/.test(line))
        .join("\n")
        .trimEnd();
      console.log(`--> ${name} (${String(seconds)} s, ${passed ? "passed" : "FAILED"}): ${description}`);
      if (text.length > 0) console.log(text);
      resolveRun({ name, passed, seconds });
    });
  });
}

/** Runs `names` with up to `jobs` at once, then the exclusive ones one at a time. */
async function runAll(names, scenarios, jobs) {
  const exclusive = (name) => scenarios.get(name).exclusive === true || scenarios.get(name).productionPainting === true;
  const queue = names.filter((name) => !exclusive(name));
  const results = [];
  const worker = async () => {
    while (queue.length > 0) {
      const name = queue.shift();
      results.push(await runChild(name, scenarios.get(name).description));
    }
  };
  await Promise.all(Array.from({ length: Math.min(jobs, queue.length) }, worker));
  for (const name of names.filter(exclusive)) results.push(await runChild(name, scenarios.get(name).description));
  return results;
}

const argumentsGiven = process.argv.slice(2);

if (argumentsGiven[0] === "--single") {
  const name = argumentsGiven[1];
  if (!scenarioNames.includes(name)) {
    console.error(`Unknown scenario: ${argumentsGiven[1]}.`);
    process.exit(2);
  }
  await runSingle(await loadScenario(name));
}

let jobs = DEFAULT_JOBS;
const requested = [];
for (let index = 0; index < argumentsGiven.length; index += 1) {
  if (argumentsGiven[index] === "--jobs") {
    jobs = Number(argumentsGiven[index + 1]);
    index += 1;
    if (!Number.isInteger(jobs) || jobs < 1) {
      console.error("--jobs takes a whole number of at least 1.");
      process.exit(2);
    }
  } else {
    requested.push(argumentsGiven[index]);
  }
}
const unknown = requested.filter((name) => !scenarioNames.includes(name));
if (unknown.length > 0) {
  console.error(`Unknown scenario: ${unknown.join(", ")}. Known: ${scenarioNames.join(", ")}.`);
  process.exit(2);
}

const scenarios = new Map();
for (const name of new Set(requested.length > 0 ? requested : scenarioNames)) {
  scenarios.set(name, await loadScenario(name));
}

const started = Date.now();
// A scenario that exports `explicitOnly = true` (real provider calls) runs only when named.
const selected = requested.length > 0 ? requested : [...scenarios.keys()].filter((name) => scenarios.get(name).explicitOnly !== true);
const results = await runAll(selected, scenarios, jobs);
const failed = results.filter((result) => !result.passed);
console.log(
  `${String(results.length - failed.length)} passed, ${String(failed.length)} failed in ${String(Math.round((Date.now() - started) / 1000))} s with up to ${String(jobs)} at once` +
    (failed.length > 0 ? `; failed: ${failed.map((result) => result.name).join(", ")}` : ""),
);
process.exit(failed.length === 0 ? 0 : 1);
