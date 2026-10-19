// Reply parsing per SPEC-026 design.md "Reply contract": trailer grammar and the rationale rule's
// plain-sentence test. Measurement only; the product parser is Rust (agent/output.rs).
const TITLE_MAX = 80, REPLY_MAX = 120, MAX_REPLIES = 3;

/** @returns {{answer:string, trailer:"none"|"ok"|"malformed", issue:string|null, title:string|null, replies:string[]}} */
export function parseReply(text) {
  const raw = (text ?? "").trim();
  const start = raw.lastIndexOf("<!-- peer-spec");
  if (start < 0) return { answer: raw, trailer: "none", issue: null, title: null, replies: [] };
  const block = raw.slice(start);
  const bad = (issue) => ({ answer: raw.slice(0, start).trim(), trailer: "malformed", issue, title: null, replies: [] });
  const close = block.indexOf("-->");
  if (close < 0) return bad("missing -->");
  if (block.slice(close + 3).trim() !== "") return bad("content after -->");
  if (!/^<!-- peer-spec[ \t]*\r?\n/.test(block)) return bad("no newline after <!-- peer-spec");
  const body = block.slice(block.indexOf("\n") + 1, close);
  let title = null; const replies = [];
  for (const line of body.split(/\r?\n/)) {
    const t = line.trim();
    if (!t) continue;
    const m = t.match(/^(title|reply):\s*(.*)$/);
    if (!m) return bad(`unknown line: ${t.slice(0, 40)}`);
    const v = m[2].trim();
    if (!v) return bad(`empty ${m[1]}`);
    if (m[1] === "title") {
      if (title !== null) return bad("two titles");
      if (v.length > TITLE_MAX) return bad("title too long");
      title = v;
    } else {
      if (replies.length >= MAX_REPLIES) return bad("more than three replies");
      if (v.length > REPLY_MAX) return bad("reply too long");
      replies.push(v);
    }
  }
  return { answer: raw.slice(0, start).trim(), trailer: "ok", issue: null, title, replies };
}

/** Rationale rule: the first line is a plain sentence (no heading, list item, quote, table row, fence; ends . ! ?). */
export function firstLinePlain(answer) {
  const first = (answer ?? "").split(/\r?\n/).find((l) => l.trim() !== "");
  if (!first) return false;
  const t = first.trim();
  if (/^(#|[-*+]\s|>|\||```|~~~|\d+[.)]\s)/.test(t)) return false;
  return /[.!?]["')\]*_`]*$/.test(t);
}

export const wordCount = (s) => s.trim().split(/\s+/).filter(Boolean).length;
/** A suggested reply that accepts an offered change (reviewed by hand in the evidence). */
export const acceptsChange = (r) => /^(yes|ok|okay|sure|go ahead|do it|please|make|apply|add|change|update|set|use|propose|draft|write|clarify|tighten|rename|fix|remove|delete)\b/i.test(r.trim());
