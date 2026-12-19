// Only protocol names, PIDs and timestamps are needed to prove transport reuse.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { StepFailure } from "../window.mjs";

export function checkCodexSessions(directory, restarted) {
  const traces = [];
  for (const path of readdirSync(directory, { recursive: true })) {
    if (!/provider-startup-[\da-f-]+\.jsonl$/.test(path)) continue;
    const entries = readFileSync(join(directory, path), "utf8").trim().split("\n").map(line => JSON.parse(line));
    const calls = entries.filter(row => row.event === "request_sent"
      && ["thread/start", "thread/resume", "turn/start"].includes(row.detail.method));
    if (!calls.length) continue;
    const process = entries.find(row => row.event === "spawned" || row.event === "process_reused");
    const methods = calls.map(row => row.detail.method).join(",");
    const started = entries[0].detail.unix_ms;
    const trace = { methods, started, process: process?.event, pid: process?.detail.pid };
    for (const call of calls) {
      const reply = entries.find(row => row.event === "received" && row.detail.id === call.detail.id && row.detail.has_result);
      if (!reply) throw new StepFailure(`Missing ${call.detail.method} acknowledgement.`);
      if (call.detail.method === "turn/start") trace.submitted = started + call.elapsed_ms;
      console.log(`    ${call.detail.method} acknowledged in ${reply.elapsed_ms - call.elapsed_ms} ms`);
    }
    traces.push(trace);
  }
  traces.sort((a, b) => a.started - b.started);
  if (traces.length !== (restarted ? 3 : 2)) throw new StepFailure(`Found ${traces.length} interactive traces.`);
  const [cold, warm, reopened] = traces;
  if (cold.process !== "spawned" || cold.methods !== "thread/start,turn/start" || !cold.pid) {
    throw new StepFailure(`Expected a single cold start, got ${cold.methods}.`);
  }
  if (warm.process !== "process_reused" || warm.pid !== cold.pid || warm.methods !== "turn/start") {
    throw new StepFailure(`The follow-up did not reuse the same Codex process and thread (${warm.methods}).`);
  }
  if (restarted && (reopened.process !== "spawned" || reopened.methods !== "thread/resume,turn/start")) {
    throw new StepFailure(`The reopened app did not resume the thread (${reopened.methods}).`);
  }
  console.log(`    follow-up reused Codex process ${warm.pid}`);
  return traces;
}
