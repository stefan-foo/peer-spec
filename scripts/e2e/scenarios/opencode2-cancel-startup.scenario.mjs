// A real Models refresh waits for the scripted OpenCode server's status response. Cancel must
// finish while that response is still held, and another refresh must populate the live table.
import { writeFileSync } from "node:fs";
import { join } from "node:path";

import { StepFailure } from "../window.mjs";
import { installFakeOpenCode2, invoke } from "./fake-provider.mjs";

export const name = "opencode2-cancel-startup";
export const description =
  "Cancel a stalled OpenCode 2 server startup in Settings > Models and refresh successfully with a fresh server";

export async function run(app) {
  const { window } = app;
  await window.waitForSelector("main.home", { timeout: 20_000 });
  await window.press(",", { ctrl: true });
  await window.waitForSelector(".settings-view");
  await window.clickByName("Models", { role: "option" });
  // The launch's discovery must have settled before installing the cold fake.
  await window.waitForName("Refresh models", { role: "button", timeout: 60_000 });
  for (const provider of ["codex", "claude"]) {
    await invoke(window, "save_provider_program", { provider, program: { enabled: false, executable_path: null } });
  }
  const release = join(app.runDirectory, "release-opencode-info");
  const requests = await installFakeOpenCode2(app, {
    info_release_file: release,
    models: [{ id: "recovered", providerID: "fixture", name: "Recovered fixture model", enabled: true, variants: [] }],
  }, { makeDefault: false });
  await window.clickByName("Refresh models", { role: "button" });
  const held = await window.waitUntil("the fake to receive its held /api/info request", () =>
    requests().find((request) => request.method === "GET" && request.path === "/api/info"), { timeout: 20_000 });
  await window.clickByName("Cancel", { role: "button" });
  await window.waitForName("Refresh models", { role: "button", timeout: 8_000 });
  if (requests().some((request) => request.path === "/api/model")) {
    throw new StepFailure("The cancelled refresh reached model discovery while its status response was held.");
  }

  writeFileSync(release, "ready");
  await window.clickByName("Refresh models", { role: "button" });
  await window.waitUntil("the recovered model to appear in the OpenCode table", () =>
    window.evaluate(`(() => {
      const model = document.querySelector('[aria-label="OpenCode models"] [title="fixture/recovered"]');
      return model?.checkVisibility() && model.textContent === "fixture/Recovered fixture model";
    })()`), { timeout: 30_000 });
  const recovered = requests().find((request) => request.method === "GET" && request.path === "/api/model");
  if (!recovered || recovered.pid === held.pid) {
    throw new StepFailure("The catalog did not come from a fresh OpenCode server after cancellation.");
  }
  await window.screenshot("01-recovered-models");
}
