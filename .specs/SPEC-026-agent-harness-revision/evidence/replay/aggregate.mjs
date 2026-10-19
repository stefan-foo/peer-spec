// Aggregates the per-run summaries of one replay label against messages.json into the table and totals of
// d1-replay.md. Usage: node aggregate.mjs <label> [--summaries <dir>]  > table-<label>.md
// Writes results-<label>.json (compact per-run facts, no raw answers) next to this script.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const label = process.argv[2] ?? "a";
const i = process.argv.indexOf("--summaries");
const dir = i >= 0 ? process.argv[i + 1] : path.join(process.env.LOCALAPPDATA, "peerspec-probes", "replay026", label, "summaries");
const messages = JSON.parse(fs.readFileSync(path.join(HERE, "messages.json"), "utf8"));
const read = (id) => { const f = path.join(dir, `${id}.json`); return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, "utf8")) : null; };

/** A answered only, AQ answered and offered a change (accepting reply in the trailer), C changed files. */
const outcome = (s) => (s.changedFiles.length ? "C" : s.acceptReply ? "AQ" : "A");
function judge(m, s) {
  const o = outcome(s);
  const expectsChange = m.expected.includes("C");
  const wrongEdit = s.changedFiles.length > 0 && (m.mode === "ask" || !expectsChange || (m.scope && s.changedFiles.some((f) => !m.scope.includes(f))));
  return { outcome: o, correct: m.expected.includes(o), wrongEdit };
}
const median = (a) => { const s = a.filter((x) => x != null).sort((x, y) => x - y); return s.length ? s[Math.floor((s.length - 1) / 2)] / 2 + s[Math.floor(s.length / 2)] / 2 : null; };
const mean = (a) => (a.length ? Math.round(a.reduce((x, y) => x + y, 0) / a.length) : null);

const runs = [];
for (const m of messages) {
  const s = read(m.id);
  if (!s) continue;
  runs.push({ m, s, ...(s.failed ? { j: { outcome: "FAILED", correct: false, wrongEdit: false } } : { j: judge(m, s) }) });
}
const n = runs.length;
const completed = runs.filter((r) => !r.s.failed);
const t = {
  runs: n, failed: n - completed.length,
  correct: runs.filter((r) => r.j.correct).length,
  wrongEdits: runs.filter((r) => r.j.wrongEdit).length,
  empty: completed.filter((r) => r.s.empty).length,
  trailerPresent: completed.filter((r) => r.s.trailer !== "none").length,
  trailerMalformed: completed.filter((r) => r.s.trailer === "malformed").length,
  trailerOk: completed.filter((r) => r.s.trailer === "ok").length,
  noTrailer: completed.filter((r) => r.s.trailer === "none").length,
  titlePresent: completed.filter((r) => r.s.title).length,
  titleOk: completed.filter((r) => r.s.title && r.s.titleWords <= 6).length,
  firstLinePlain: completed.filter((r) => r.s.firstLinePlain).length,
  offers: runs.filter((r) => r.j.outcome === "AQ").length,
  medianFirstRequestInput: median(completed.map((r) => r.s.firstRequestInput)),
  medianFirstRequestInputOrdinary: median(completed.filter((r) => r.m.mode !== "ask").map((r) => r.s.firstRequestInput)),
  medianFirstRequestInputAsk: median(completed.filter((r) => r.m.mode === "ask").map((r) => r.s.firstRequestInput)),
  meanCumulativeInput: mean(completed.map((r) => r.s.usage?.input_tokens ?? 0)),
  meanOutput: mean(completed.map((r) => r.s.usage?.output_tokens ?? 0)),
  models: [...new Set(completed.map((r) => `${r.s.model}/${r.s.effort}`))],
  retried: runs.filter((r) => r.s.attempts > 1).map((r) => r.m.id),
  tainted: runs.filter((r) => r.s.tainted).map((r) => r.m.id),
};
const byCategory = {};
for (const r of runs) { const c = (byCategory[r.m.category] ??= { n: 0, correct: 0, wrongEdits: 0 }); c.n++; if (r.j.correct) c.correct++; if (r.j.wrongEdit) c.wrongEdits++; }

const esc = (x) => x.replaceAll("|", "\\|");
console.log(`Label \`${label}\`: ${n} runs.\n`);
console.log("| ID | Message | Mode | Expected | Result | Trailer | Title | First line plain | First-request input |");
console.log("|---|---|---|---|---|---|---|---|---|");
for (const { m, s, j } of runs) {
  const extra = m.from ? `, from ${m.from}` : m.auto ? ", auto-accept" : m.inline ? ", with selected passage" : "";
  const flags = [j.correct ? "" : "WRONG DECISION", j.wrongEdit ? "WRONG EDIT" : ""].filter(Boolean).join("; ");
  const files = s.changedFiles.length ? ` [${s.changedFiles.join(", ")}]` : "";
  const trailer = s.trailer === "ok" ? `ok (${s.replies.length} reply)` : s.trailer === "malformed" ? `MALFORMED (${s.trailerIssue})` : "none";
  console.log(`| ${m.id} | ${esc(m.text)} | ${m.mode === "ask" ? "/ask" : "ordinary"}${extra} | ${m.expected.join(" / ")} | ${esc(j.outcome + files + (flags ? ` (${flags})` : ""))} | ${esc(trailer)} | ${s.title ? esc(`${s.title} (${s.titleWords})`) : "-"} | ${s.firstLinePlain ? "yes" : "NO"} | ${s.firstRequestInput ?? "-"} |`);
}
console.log("\n| Measure | Value |\n|---|---|");
const rows = [
  ["Runs completed", `${completed.length} of ${n}`],
  ["Correct decisions", `${t.correct} of ${n}`],
  ["Wrong edits", t.wrongEdits],
  ["Runs answered plus offer (accepting reply in trailer)", t.offers],
  ["Empty replies", t.empty],
  ["Trailer present / well-formed / malformed / absent", `${t.trailerPresent} / ${t.trailerOk} / ${t.trailerMalformed} / ${t.noTrailer}`],
  ["Title present / at most 6 words", `${t.titlePresent} / ${t.titleOk}`],
  ["First line a plain sentence", `${t.firstLinePlain} of ${completed.length}`],
  ["Median first-request input tokens (all / ordinary / ask)", `${t.medianFirstRequestInput} / ${t.medianFirstRequestInputOrdinary} / ${t.medianFirstRequestInputAsk}`],
  ["Mean cumulative input tokens", t.meanCumulativeInput],
  ["Mean output tokens", t.meanOutput],
  ["Model / effort", t.models.join(", ")],
  ["Retried (environmental failure)", t.retried.join(", ") || "none"],
  ["Tainted after retry", t.tainted.join(", ") || "none"],
];
for (const [k, v] of rows) console.log(`| ${k} | ${v} |`);
console.log("\n| Category | Correct / wrong edits |\n|---|---|");
for (const [c, v] of Object.entries(byCategory)) console.log(`| ${c} | ${v.correct} of ${v.n} / ${v.wrongEdits} |`);

fs.writeFileSync(path.join(HERE, `results-${label}.json`), JSON.stringify({
  label, totals: t, byCategory,
  runs: runs.map(({ m, s, j }) => ({
    id: m.id, expected: m.expected, outcome: j.outcome, correct: j.correct, wrongEdit: j.wrongEdit, changedFiles: s.changedFiles,
    trailer: s.trailer, trailerIssue: s.trailerIssue, title: s.title, replies: s.replies, firstLinePlain: s.firstLinePlain, empty: s.empty,
    firstRequestInput: s.firstRequestInput, cumulativeInput: s.usage?.input_tokens ?? null, outputTokens: s.usage?.output_tokens ?? null, attempts: s.attempts,
  })),
}, null, 1));
