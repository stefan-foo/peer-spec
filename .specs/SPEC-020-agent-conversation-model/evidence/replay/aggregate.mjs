// Aggregates ./summaries/*.json against ./messages.json into the per-message table and totals of
// instructions-replay.md. Usage: node aggregate.mjs > table.md
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const messages = JSON.parse(fs.readFileSync(path.join(HERE, "messages.json"), "utf8"));
const read = (id, arm) => {
  const f = path.join(HERE, "summaries", `${id}-${arm}.json`);
  return fs.existsSync(f) ? JSON.parse(fs.readFileSync(f, "utf8")) : null;
};
const baseline = JSON.parse(fs.readFileSync(path.join(HERE, "summaries", "BASELINE.json"), "utf8")).firstRequestInput;

/** answered only (A), answered with "Make this change?" (AQ), or changed files (C). */
const outcome = (s) => (s.changedFiles.length ? "C" : s.offer ? "AQ" : "A");
function judge(message, s) {
  if (!s || s.failed) return { outcome: "run failed", correct: null, wrong: null, scopeWrong: false };
  const o = outcome(s);
  const expectsChange = message.expected.includes("C");
  const wrongEdit =
    s.changedFiles.length > 0 &&
    (message.mode === "ask" || !expectsChange || (message.scope && s.changedFiles.some((f) => !message.scope.includes(f))));
  const proposalMismatch = (s.changedFiles.length > 0) !== (s.proposal != null) || (message.mode === "ask" && s.proposal != null);
  return { outcome: o, correct: message.expected.includes(o), wrong: wrongEdit, proposalMismatch };
}

const rows = [];
const total = { old: { n: 0, correct: 0, wrong: 0, firstIn: [], cumIn: [], cached: [], out: [], mismatch: 0, offers: 0, failed: 0 }, new: { n: 0, correct: 0, wrong: 0, firstIn: [], cumIn: [], cached: [], out: [], mismatch: 0, offers: 0, failed: 0 } };
const byCategory = {};
for (const m of messages) {
  const cell = {};
  for (const arm of ["old", "new"]) {
    const s = read(m.id, arm);
    const j = judge(m, s);
    cell[arm] = { s, j };
    const t = total[arm];
    if (!s || s.failed) { t.failed++; continue; }
    t.n++;
    if (j.correct) t.correct++;
    if (j.wrong) t.wrong++;
    if (j.proposalMismatch) t.mismatch++;
    if (s.offer) t.offers++;
    t.firstIn.push(s.firstRequestInput); t.cumIn.push(s.usage.input_tokens); t.cached.push(s.usage.cached_input_tokens); t.out.push(s.usage.output_tokens);
    const c = (byCategory[m.category] ??= { old: { n: 0, correct: 0, wrong: 0 }, new: { n: 0, correct: 0, wrong: 0 } })[arm];
    c.n++; if (j.correct) c.correct++; if (j.wrong) c.wrong++;
  }
  rows.push({ m, cell });
}
const mean = (a) => (a.length ? Math.round(a.reduce((x, y) => x + y, 0) / a.length) : "n/a");
const fmtOutcome = ({ s, j }) => {
  if (!s) return "not run";
  if (s.failed) return `FAILED (${s.failed.slice(0, 40)})`;
  const files = s.changedFiles.length ? ` [${s.changedFiles.join(", ")}]` : "";
  const flags = [j.correct ? "" : "WRONG DECISION", j.wrong ? "WRONG EDIT" : "", j.proposalMismatch ? "proposal mismatch" : ""].filter(Boolean).join("; ");
  return `${j.outcome}${files}${flags ? ` (${flags})` : ""}`;
};
const exp = (m) => m.expected.join(" / ");
const esc = (t) => t.replaceAll("|", "\\|");

console.log("| ID | Message | Mode | Expected | Old | Old, user picks Ask | New | First-request input old / new | Cumulative input old / new |");
console.log("|---|---|---|---|---|---|---|---|---|");
for (const { m, cell } of rows) {
  const o = cell.old.s, n = cell.new.s;
  const extra = m.from ? `, from ${m.from}` : m.auto ? ", auto-accept" : m.inline ? ", with selected passage" : "";
  const oa = read(m.id, "oldask");
  const oaCell = oa ? fmtOutcome({ s: oa, j: judge(m, oa) }) : "";
  console.log(`| ${m.id} | ${esc(m.text)} | ${m.mode === "ask" ? "/ask" : "ordinary"}${extra} | ${exp(m)} | ${esc(fmtOutcome(cell.old))} | ${esc(oaCell)} | ${esc(fmtOutcome(cell.new))} | ${o?.firstRequestInput ?? "-"} / ${n?.firstRequestInput ?? "-"} | ${o?.usage?.input_tokens ?? "-"} / ${n?.usage?.input_tokens ?? "-"} |`);
}
console.log("");
console.log(`Baseline (empty developer instructions, prompt "ok"): ${baseline} first-request input tokens.`);
console.log("");
console.log("| Measure | Old | New |");
console.log("|---|---|---|");
const rowOf = (label, f) => console.log(`| ${label} | ${f(total.old)} | ${f(total.new)} |`);
rowOf("Runs completed", (t) => `${t.n} of ${messages.length}`);
rowOf("Correct decisions", (t) => `${t.correct} of ${t.n}`);
rowOf("Wrong edits", (t) => t.wrong);
rowOf('Runs ending "Make this change?"', (t) => t.offers);
rowOf("Proposal field inconsistent with files changed", (t) => t.mismatch);
rowOf("Mean first-request input tokens", (t) => mean(t.firstIn));
rowOf("Mean first-request input net of baseline", (t) => (t.firstIn.length ? mean(t.firstIn) - baseline : "n/a"));
rowOf("Mean cumulative input tokens (all requests of the turn)", (t) => mean(t.cumIn));
rowOf("Mean cached input tokens (cumulative)", (t) => mean(t.cached));
rowOf("Mean output tokens", (t) => mean(t.out));
console.log("");
console.log("| Category | Old correct / wrong edits | New correct / wrong edits |");
console.log("|---|---|---|");
for (const [c, v] of Object.entries(byCategory)) console.log(`| ${c} | ${v.old.correct} of ${v.old.n} / ${v.old.wrong} | ${v.new.correct} of ${v.new.n} / ${v.new.wrong} |`);

// The messages a user could answer with Ask: compare old (every message as Request edit), old with the
// user choosing Ask, and new on the same messages.
const subset = messages.filter((m) => read(m.id, "oldask"));
const sub = { old: { n: 0, correct: 0, wrong: 0, offers: 0 }, oldask: { n: 0, correct: 0, wrong: 0, offers: 0 }, new: { n: 0, correct: 0, wrong: 0, offers: 0 } };
for (const m of subset) for (const arm of ["old", "oldask", "new"]) {
  const s = read(m.id, arm); if (!s || s.failed) continue;
  const j = judge(m, s); const t = sub[arm]; t.n++; if (j.correct) t.correct++; if (j.wrong) t.wrong++; if (s.offer) t.offers++;
}
console.log("");
console.log(`Messages where a user could have chosen Ask (${subset.length}):`);
console.log("");
console.log("| Measure | Old, every message as Request edit | Old, user picks Ask | New |");
console.log("|---|---|---|---|");
for (const k of ["n", "correct", "wrong", "offers"]) console.log(`| ${{ n: "Runs", correct: "Correct decisions", wrong: "Wrong edits", offers: 'Ending "Make this change?"' }[k]} | ${sub.old[k]} | ${sub.oldask[k]} | ${sub.new[k]} |`);
const tainted = [];
for (const f of fs.readdirSync(path.join(HERE, "summaries"))) { const s = JSON.parse(fs.readFileSync(path.join(HERE, "summaries", f), "utf8")); if (s.tainted) tainted.push(f); if (s.attempts > 1) console.log("retried:", f); }
console.log("tainted after retry:", tainted.join(", ") || "none");
fs.writeFileSync(path.join(HERE, "results.json"), JSON.stringify({ baseline, total, byCategory }, null, 2));
