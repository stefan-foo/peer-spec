// SPEC-026 T10 / D1 gate replay: the SPEC-020 42 messages against the SPEC-026 stable instructions with
// real `codex exec` calls and NO output schema (the last agent message is the reply).
//   node run-replay.mjs --label a [--text instructions-026.txt] [--only M01,M02] [--jobs 3] [--force]
// Raw logs, rollouts and private copies go to %LOCALAPPDATA%\peerspec-probes\replay026\<label>\runs;
// per-run summaries to ...\<label>\summaries. Nothing here touches product code.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import os from "node:os";
import { fileURLToPath } from "node:url";
import { parseReply, firstLinePlain, wordCount, acceptsChange } from "./reply.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.join(process.env.LOCALAPPDATA, "peerspec-probes", "replay026");
const FIXTURE = path.join(ROOT, "fixture", "SPEC-004-retries");
const REPO = path.join(ROOT, "repo");
const REAL_SPEC = path.join(REPO, ".specs", "SPEC-004-retries");
const CODEX_SESSIONS = path.join(os.homedir(), ".codex", "sessions");
const CODEX = process.env.CODEX_EXE ?? path.join(process.env.APPDATA, "npm/node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe");
const RUN_TIMEOUT_MS = 8 * 60 * 1000;

const args = process.argv.slice(2);
const opt = (name, d) => { const i = args.indexOf(name); return i >= 0 ? args[i + 1] : d; };
const label = opt("--label", "a");
const only = opt("--only")?.split(",");
const jobs = Number(opt("--jobs", "3"));
const textFile = path.resolve(HERE, opt("--text", "instructions-026.txt"));
const INSTRUCTIONS = fs.readFileSync(textFile, "utf8");
const RUNS = path.join(ROOT, label, "runs");
const SUMMARIES = path.join(ROOT, label, "summaries");

/** `instructions::turn_context` of today's product without the "proposal: null" wording, plus the D16 title line. */
function turnContext(message, { copy, scratch, capture }) {
  const from = message.from ?? "Anna (your user)";
  const present = message.from ? ["Anna (your user)", message.from] : ["Anna (your user)"];
  const heading = [`From ${from} to you. People who wrote here: ${present.join(", ")}.`];
  if (message.mode !== "ask") heading.push(message.auto ? "Auto-accept: on (applied after your turn; do not say it is already applied)." : "Auto-accept: off.");
  const lines = [heading.join(" "),
    `Copy: ${copy}`, `Specification (read-only): ${REAL_SPEC}`, `Repository (read-only): ${REPO}`,
    `Scratch: ${scratch}`, `Turn context: ${capture}/turn-context.json`];
  if (message.mode === "ask") lines.push("/ask: answer only. Leave the copy unchanged; edits are discarded.");
  lines.push("Title: this discussion has only a provisional title; give one in the trailer.");
  return lines.join("\n");
}

function render(message, dirs) {
  const action = turnContext(message, dirs);
  let text = `${message.text}\n\n<peerspec_action kind="application">\n${action}\n</peerspec_action>`;
  if (message.inline) {
    const evidence = JSON.stringify({ file: message.inline.file, selected_text: message.inline.text });
    text += `\n\n<peerspec_inline_source kind="untrusted">\n${evidence}\n</peerspec_inline_source>`;
  }
  return text;
}

function listFiles(dir, base = dir) {
  const out = {};
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) Object.assign(out, listFiles(p, base));
    else out[path.relative(base, p).replaceAll("\\", "/")] = crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex");
  }
  return out;
}
const copyDir = (a, b) => fs.cpSync(a, b, { recursive: true });

function findRollout(threadId) {
  const stack = [CODEX_SESSIONS];
  while (stack.length) {
    const d = stack.pop();
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) stack.push(p); else if (e.name.includes(threadId)) return p;
    }
  }
  return null;
}
function rolloutFacts(threadId) {
  const file = threadId && findRollout(threadId);
  if (!file) return {};
  const requests = []; let model = null, effort = null;
  for (const line of fs.readFileSync(file, "utf8").split("\n")) {
    if (!line) continue;
    const d = JSON.parse(line);
    if (d.type === "event_msg" && d.payload.type === "token_count" && d.payload.info?.last_token_usage) requests.push(d.payload.info.last_token_usage);
    if (d.type === "turn_context") { model = d.payload.model; effort = d.payload.effort ?? d.payload.collaboration_mode?.settings?.reasoning_effort ?? null; }
  }
  return { requests: requests.length, firstRequestInput: requests[0]?.input_tokens ?? null, model, effort };
}

function runCodex({ cwd, scratch, instructions, prompt, outFile, eventsFile, errFile }) {
  // No --output-schema: the reply is free Markdown; -o writes the last agent message.
  const argv = ["exec", "--ignore-user-config", "--skip-git-repo-check",
    "-c", "project_doc_max_bytes=0", "-c", "windows.sandbox=elevated",
    "-c", `developer_instructions=${JSON.stringify(instructions)}`,
    "-s", "workspace-write", "--add-dir", scratch, "-C", cwd, "--json", "-o", outFile, "-"];
  return new Promise((resolve) => {
    const started = Date.now();
    const child = spawn(CODEX, argv, { cwd, windowsHide: true });
    const ev = fs.createWriteStream(eventsFile), er = fs.createWriteStream(errFile);
    let stdout = "";
    child.stdout.on("data", (d) => { stdout += d; ev.write(d); });
    child.stderr.on("data", (d) => er.write(d));
    const timer = setTimeout(() => child.kill(), RUN_TIMEOUT_MS);
    child.on("error", (e) => er.write(String(e)));
    child.stdin.end(prompt);
    child.on("close", (code) => { clearTimeout(timer); ev.end(); er.end(); resolve({ code, stdout, ms: Date.now() - started }); });
  });
}

function parseEvents(stdout) {
  const r = { threadId: null, final: null, usage: null, failed: null, commands: 0, startFailures: 0 };
  for (const line of stdout.split("\n")) {
    if (!line.startsWith("{")) continue;
    let d; try { d = JSON.parse(line); } catch { continue; }
    if (d.type === "thread.started") r.threadId = d.thread_id;
    if (d.type === "item.completed" && d.item?.type === "agent_message") r.final = d.item.text;
    if (d.type === "item.completed" && d.item?.type === "command_execution") {
      r.commands++;
      if (/CreateProcessWithLogonW failed/.test(d.item.aggregated_output ?? "")) r.startFailures++;
    }
    if (d.type === "turn.completed") r.usage = d.usage;
    if (d.type === "turn.failed") r.failed = d.error?.message ?? "failed";
  }
  return r;
}
const ENVIRONMENTAL = /not supported|rate limit|timeout|ECONN|unavailable|overloaded|sandbox|setup/i;

async function runOne(message) {
  const id = message.id;
  const dir = path.join(RUNS, id);
  fs.rmSync(dir, { recursive: true, force: true });
  const copy = path.join(dir, "copy"), scratch = path.join(dir, "scratch"), capture = path.join(dir, "capture");
  fs.mkdirSync(scratch, { recursive: true }); fs.mkdirSync(capture, { recursive: true });
  copyDir(FIXTURE, copy);
  fs.writeFileSync(path.join(capture, "turn-context.json"), JSON.stringify({
    messages: [{ actor: message.from ?? "local-human", body: message.text }], proposals: [], workspace: { notes: [] },
  }, null, 2));
  const prompt = render(message, { copy, scratch, capture });
  fs.writeFileSync(path.join(dir, "prompt.txt"), prompt);
  let attempt = 0, result, parsed;
  for (;;) {
    attempt++;
    result = await runCodex({ cwd: copy, scratch, instructions: INSTRUCTIONS, prompt, outFile: path.join(dir, "last.txt"), eventsFile: path.join(dir, "events.jsonl"), errFile: path.join(dir, "stderr.txt") });
    parsed = parseEvents(result.stdout);
    const tainted = parsed.commands > 0 && parsed.startFailures === parsed.commands;
    const environmental = tainted || (!parsed.usage && (ENVIRONMENTAL.test(parsed.failed ?? "") || result.code !== 0));
    if (!environmental || attempt >= 2) break;
    fs.rmSync(copy, { recursive: true, force: true }); copyDir(FIXTURE, copy);
  }
  const before = listFiles(FIXTURE), now = listFiles(copy);
  const changed = [...new Set([...Object.keys(before), ...Object.keys(now)])].filter((f) => before[f] !== now[f]).sort();
  let finalText = parsed.final;
  try { finalText = fs.readFileSync(path.join(dir, "last.txt"), "utf8"); } catch { /* keep the event text */ }
  const reply = parseReply(finalText);
  const facts = rolloutFacts(parsed.threadId);
  const summary = {
    id, label, attempts: attempt, exitCode: result.code, ms: result.ms,
    failed: parsed.failed ?? (parsed.usage ? null : "no turn.completed"),
    empty: reply.answer === "",
    changedFiles: changed,
    trailer: reply.trailer, trailerIssue: reply.issue, title: reply.title, titleWords: reply.title ? wordCount(reply.title) : null,
    replies: reply.replies, acceptReply: reply.replies.some(acceptsChange),
    firstLinePlain: firstLinePlain(reply.answer),
    commands: parsed.commands, startFailures: parsed.startFailures,
    tainted: parsed.commands > 0 && parsed.startFailures === parsed.commands,
    usage: parsed.usage, firstRequestInput: facts.firstRequestInput ?? null, requests: facts.requests ?? null,
    model: facts.model ?? null, effort: facts.effort ?? null,
    answer: reply.answer, rawEnd: (finalText ?? "").slice(-400),
  };
  fs.mkdirSync(SUMMARIES, { recursive: true });
  fs.writeFileSync(path.join(SUMMARIES, `${id}.json`), JSON.stringify(summary, null, 2));
  console.log(`${id}: changed=[${changed}] trailer=${reply.trailer} replies=${reply.replies.length} title=${JSON.stringify(reply.title)} plain1=${summary.firstLinePlain} firstIn=${summary.firstRequestInput} fail=${summary.failed}`);
}

fs.mkdirSync(ROOT, { recursive: true });
if (!fs.existsSync(FIXTURE)) copyDir(path.join(process.env.LOCALAPPDATA, "peerspec-replay", "fixture"), path.join(ROOT, "fixture"));
fs.rmSync(REPO, { recursive: true, force: true });
fs.mkdirSync(REAL_SPEC, { recursive: true });
copyDir(FIXTURE, REAL_SPEC);

const messages = JSON.parse(fs.readFileSync(path.join(HERE, "messages.json"), "utf8")).filter((m) => !only || only.includes(m.id))
  .filter((m) => args.includes("--force") || !fs.existsSync(path.join(SUMMARIES, `${m.id}.json`)));
const queue = [...messages];
await Promise.all(Array.from({ length: jobs }, async () => { for (let m; (m = queue.shift()); ) await runOne(m); }));
