import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { invoke } from "./fake-provider.mjs";

export const name = "antigravity-answer";
export const description = "The direct Antigravity connection stays unavailable to Settings and explicit requests";

export async function run(app) {
  const { window } = app;
  for (const provider of ["codex", "claude", "opencode"]) {
    await invoke(window, "save_provider_program", {provider, program: {enabled: false, executable_path: null}});
  }
  const setup = await invoke(window, "discover_agent", { operation_id: randomUUID() });
  assert.ok(setup.providers.some(status => status.provider === "opencode"));
  assert.ok(setup.providers.every(status => status.provider !== "antigravity"));
  assert.ok(setup.models.every(model => model.provider !== "antigravity"));
  await assert.rejects(invoke(window, "save_provider_program", {
    provider: "antigravity", program: { enabled: true, executable_path: null },
  }), /direct Google Antigravity connection is unavailable/);
}
