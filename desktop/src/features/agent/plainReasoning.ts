/**
 * A reasoning step's text as plain prose (SPEC-026 D12): the provider writes its summary in Markdown,
 * and the work line shows it the way Codex and Claude Code show their own reasoning, without the
 * markers. Removes heading hashes, bold and italic markers, backticks, quote marks and list bullets,
 * and keeps the lines and the words. Nothing is rendered as Markdown, and a title line stays the first line.
 *
 * Text arrives while it streams, so an emphasis marker that is not closed yet is removed too (`**`
 * and `__` always; a single `*` or `_` only as a pair), which keeps the markers from flashing.
 */
export function plainReasoning(text: string): string {
  return text.split("\n").map(plainLine).join("\n").trimEnd();
}

function plainLine(line: string): string {
  return line
    .replace(/^\s{0,3}#{1,6}(?:\s+|$)/, "")
    .replace(/^(?:\s*>)+\s?/, "")
    .replace(/^(\s*)(?:[-*+]|\d+[.)])\s+/, "$1")
    .replace(/(\*\*|__)/g, "")
    .replace(/(^|[^\w*])\*([^\s*](?:[^*]*[^\s*])?)\*(?![\w*])/g, "$1$2")
    .replace(/(^|[^\w_])_([^\s_](?:[^_]*[^\s_])?)_(?![\w_])/g, "$1$2")
    .replace(/`+/g, "");
}
