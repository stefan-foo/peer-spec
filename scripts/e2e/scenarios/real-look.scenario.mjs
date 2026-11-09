// Real agents calling `look_at_design` (opt-in; runs only when named; paid model calls): in a
// specification with a design, each installed provider is asked to look at the screen once and
// describe it; the turn's work line must list "Viewed an image" with the stored picture of the
// agent's copy. Proves the app's own launch of each provider reaches Peer Spec's tool server
// (SPEC-035 D7), which the fake providers do not. Run deliberately with `node scripts/e2e/run.mjs real-look`.
// PEER_SPEC_E2E_REAL_PROVIDERS (default "claude,codex") picks the providers; PEER_SPEC_REAL_CLAUDE /
// PEER_SPEC_REAL_CODEX override the executables and PEER_SPEC_REAL_CODEX_MODEL names Codex's model.

import { randomUUID } from "node:crypto";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { fixtureSpecification } from "./agent-edit.mjs";
import { TRANSCRIPT, openDiscussionRow } from "./conversation-steps.mjs";
import { SELECT, installSelectFixture, openDesign } from "./design-steps.mjs";
import { ask, invoke } from "./fake-provider.mjs";
import { addFixtureProject } from "./fixture-project.mjs";

export const name = "real-look";
export const explicitOnly = true;
export const description =
  "real Claude Code and Codex turns in a design discussion call look_at_design: the work line lists Viewed an image with the stored picture";

const PROVIDERS = {
  claude: {
    executable: process.env.PEER_SPEC_REAL_CLAUDE ?? join(homedir(), ".local", "bin", "claude.exe"),
    choice: { model: { provider: "claude", model_id: "haiku" }, reasoning_effort: null, integrations: null },
  },
  codex: {
    executable: process.env.PEER_SPEC_REAL_CODEX ?? join(process.env.APPDATA ?? "", "npm", "node_modules", "@openai", "codex",
      "node_modules", "@openai", "codex-win32-x64", "vendor", "x86_64-pc-windows-msvc", "bin", "codex.exe"),
    choice: { model: { provider: "codex", model_id: process.env.PEER_SPEC_REAL_CODEX_MODEL ?? null }, reasoning_effort: null, integrations: null },
  },
};

const TURN_TIMEOUT = 240_000;
const REQUEST = `Call the look_at_design tool exactly once for the screen ${SELECT} at width 800 and height 600, then describe in one short sentence what the page shows. Do not create, change or read any files.`;

export async function run(app) {
  const providers = (process.env.PEER_SPEC_E2E_REAL_PROVIDERS ?? "claude,codex").split(",").map((value) => value.trim()).filter(Boolean);
  installSelectFixture(app.projectDirectory);
  await addFixtureProject(app);
  for (const provider of providers) {
    const setup = PROVIDERS[provider];
    if (setup === undefined) throw new StepFailure(`Unknown provider ${provider}`);
    if (!existsSync(setup.executable)) throw new StepFailure(`${provider} is not installed at ${setup.executable}`);
    await invoke(app.window, "save_provider_program", { provider, program: { enabled: true, executable_path: setup.executable } });
  }
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  const specification = await fixtureSpecification(window);
  await openDesign(window, SELECT);

  for (const provider of providers) {
    await window.evaluate(`void window.__TAURI_INTERNALS__.invoke("discover_agent", ${JSON.stringify({ operation_id: randomUUID() })}).catch(() => {}); true`);
    const wanted = PROVIDERS[provider].choice;
    const listed = (setup) => {
      const offered = setup?.models.filter((candidate) => candidate.provider === wanted.model.provider) ?? [];
      if (wanted.model.model_id !== null) return offered.find((candidate) => candidate.id === wanted.model.model_id);
      return offered.find((candidate) => candidate.id.includes("mini")) ?? offered[0];
    };
    const model = await window.waitUntil(`${provider} to list ${wanted.model.model_id ?? "a model"}`,
      async () => listed(await invoke(window, "latest_agent_setup")), { timeout: 180_000 });
    const choice = { ...wanted, model: { ...wanted.model, model_id: model.id }, reasoning_effort: model.default_reasoning_effort };
    await invoke(window, "configure_agent", { defaults: { model: choice.model, reasoning_effort: choice.reasoning_effort } });

    const asked = `${REQUEST} (${provider})`;
    const turn = await ask(window, specification.id, asked, choice, { answerOnly: true });
    const runId = turn.action.TurnStarted?.run_id ?? turn.action.StartedNewTurn?.run_id;
    if (runId === undefined) throw new StepFailure(`${provider}: the question started no turn: ${JSON.stringify(turn.action)}.`);
    await openDiscussionRow(window, asked);
    const row = await window.waitUntil(`${provider}: the look row with its thumbnail`, async () => {
      const run = await invoke(window, "agent_run", { run_id: runId });
      if (run.status === "Failed") throw new StepFailure(`${provider}'s run failed: ${run.error ?? "no error"}.`);
      if (["Running", "Preparing", "Queued"].includes(run.status)) return null;
      return window.evaluateInFrame(TRANSCRIPT, `(() => {
        const item = document.querySelector(".discussion-work li.work-look");
        const group = item?.closest('details.work-group-details');
        if (group && !group.open) group.querySelector(':scope > summary').click();
        const image = item?.querySelector("img");
        if (!image?.complete || image.naturalWidth === 0) return null;
        return { verb: item.querySelector(".work-verb")?.textContent, natural: [image.naturalWidth, image.naturalHeight] };
      })()`).catch(() => null);
    }, { timeout: TURN_TIMEOUT });
    if (row.verb !== "Viewed an image") throw new StepFailure(`${provider}: the look row reads ${JSON.stringify(row)}.`);
    if (row.natural[0] !== 800 || row.natural[1] !== 600) throw new StepFailure(`${provider}: the stored picture is ${row.natural.join(" × ")}; expected 800 × 600.`);
    await window.screenshot(`${provider}-01-viewed-an-image`);
  }
}
