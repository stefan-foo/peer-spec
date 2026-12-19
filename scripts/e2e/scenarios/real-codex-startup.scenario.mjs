// Opt-in only. Submit two short requests from the actual project composer on a ChatGPT plan.
// The fixture, preferences and startup traces belong to this run's disposable data directory.
import { checkCodexSessions } from "./codex-startup-traces.mjs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { invoke } from "./fake-provider.mjs";
import { addFixtureProject, FIXTURE_PROJECT_NAME } from "./fixture-project.mjs";

export const name = "real-codex-startup";
export const explicitOnly = true;
export const exclusive = true;
export const description = "Time Codex discovery and verify that the same process and thread handle a follow-up";

const THREAD = "section.home-project-thread";
const FRAME = THREAD + " iframe.content-surface-frame";

async function subscriptionModel(window, id) {
  const setup = await invoke(window, "latest_agent_setup");
  const codex = setup?.providers.find(provider => provider.provider === "codex");
  if (codex?.state !== "Ready" || !codex.sign_in.SignedIn?.method?.Subscription) {
    throw new StepFailure("This check requires an installed Codex signed in through a ChatGPT subscription.");
  }
  const model = setup.models.find(model => model.provider === "codex" && model.id === id);
  if (!model) throw new StepFailure("PEER_SPEC_REAL_CODEX_MODEL must name an advertised ChatGPT model.");
  return model;
}

/** Wait for a new run, then for its posted answer in the visible transcript. */
async function send(window, model, first, second, previous) {
  const composer = previous ? THREAD : ".home-start-composer";
  await window.click(composer + " textarea");
  await window.type(`Reply with only "${first}" joined to "${second}". No tools, files or other actions.`);
  await window.waitForSelector(composer + ' button[aria-label="Send"]:enabled');
  const sent = Date.now();
  await window.press("Enter");
  await window.waitForSelector(FRAME);
  const id = await window.waitUntil("a new transcript run", async () => {
    const latest = await window.evaluateInFrame(FRAME, '[...document.querySelectorAll(".discussion-work[id]")].at(-1)?.id.slice(5)');
    return latest !== previous?.id && latest;
  }, { timeout: 20_000 });
  let firstText;
  const result = await window.waitUntil("a posted answer or a failed run", async () => {
    const run = await invoke(window, "agent_run", { run_id: id });
    if (["Failed", "Stopped", "Interrupted", "WaitingForAnswers"].includes(run.status)) return run;
    const transcript = await window.evaluateInFrame(FRAME, `(() => {
      const replies = [...document.querySelectorAll(".discussion-message.is-agent .discussion-message-body")];
      const current = replies.find(node => node.checkVisibility() && node.innerText.includes(${JSON.stringify(first)}));
      return {
        text: current?.innerText,
        working: !!document.querySelector(".discussion-work.is-running"),
      };
    })()`);
    if (transcript.text && firstText === undefined) firstText = Date.now() - sent;
    return run.status === "Completed" && !transcript.working && transcript.text?.includes(first + second) && run;
  }, { timeout: 180_000 }).catch(async error => {
    // An active turn would otherwise hold the harness at the quit confirmation.
    await invoke(window, "stop_agent", { run_id: id });
    throw error;
  });
  if (result.status !== "Completed" || result.effective_model?.provider !== "codex" || result.effective_model.model_id !== model.id) {
    throw new StepFailure(`Unexpected Codex result (${result.status}, ${result.failure_kind ?? "no failure kind"}).`);
  }
  console.log(`    ${model.id} ${previous ? "follow-up" : "first request"} to visible answer prefix in ${firstText} ms, settled in ${Date.now() - sent} ms`);
  return { id, sent, firstText };
}

export async function run(app) {
  const id = process.env.PEER_SPEC_REAL_CODEX_MODEL;
  await addFixtureProject(app);
  const model = await subscriptionModel(app.window, id);
  for (const key of ["plugins_enabled", "mcp_servers_enabled", "skills_enabled", "debug_diagnostics"]) {
    await invoke(app.window, "save_session_switch", { switch: key, enabled: key === "debug_diagnostics" });
  }
  await invoke(app.window, "configure_agent", { defaults: {
    model: { provider: "codex", model_id: id },
    reasoning_effort: model.reasoning_efforts.includes("low") ? "low" : model.default_reasoning_effort,
  } });
  await app.quit();
  const launch = Date.now();
  await app.restart();
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 30_000 });
  console.log(`    Home in ${Date.now() - launch} ms`);
  await subscriptionModel(window, id);
  console.log(`    saved model ready in ${Date.now() - launch} ms`);
  await window.click(`[role=treeitem][aria-label^=${JSON.stringify(FIXTURE_PROJECT_NAME)}] > .tree-row-project`);
  await window.waitUntil("the saved model on the composer", () => window.evaluate(`
    [...document.querySelectorAll(".home-start-composer .composer-chip-name")]
      .some(chip => chip.textContent === ${JSON.stringify(model.display_name)})`));
  const first = await send(window, model, "TEAL", "71", null);
  const followUp = await send(window, model, "ROSE", "87", first);
  await window.screenshot("codex-replies");
  const traces = checkCodexSessions(join(app.runDirectory, "data"), false);
  for (const [index, request] of [first, followUp].entries()) {
    const elapsed = traces[index].submitted - request.sent;
    if (!Number.isFinite(elapsed) || elapsed < 0 || elapsed > request.firstText) {
      throw new StepFailure("The Codex turn trace did not fall within the timed request.");
    }
    console.log(`    ${index ? "Follow-up" : "First request"} from Send to turn/start ${elapsed} ms, ` +
      `turn/start to visible answer ${request.firstText - elapsed} ms`);
  }
}
