/**
 * The skill completion token (`conversations-review.md` §7, `SkillCompletionToken`): a `$` that
 * starts the text or follows whitespace, then letters, digits and `-_:./`, around the caret. The
 * characters after the caret that continue the token are replaced too. Ranges are UTF-16 code
 * units, the textarea's coordinates.
 */
export interface SkillToken {
  /** Where the `$` is. */
  start: number;
  /** After the last character the completion replaces. */
  end: number;
  /** What was typed after the `$`, up to the caret. */
  query: string;
}

const tokenCharacters = /^[\p{L}\p{M}\p{N}\-_:./]*$/u;
const leadingTokenCharacters = /^[\p{L}\p{M}\p{N}\-_:./]*/u;

/** The token at `caret` (a collapsed selection), or `null` when the caret is not in one. */
export function findSkillToken(text: string, caret: number): SkillToken | null {
  if (caret < 0 || caret > text.length) return null;
  const before = text.slice(0, caret);
  const dollar = before.lastIndexOf("$");
  if (dollar < 0) return null;
  if (dollar > 0 && !/\s/u.test(before.charAt(dollar - 1))) return null;
  const query = before.slice(dollar + 1);
  if (!tokenCharacters.test(query)) return null;
  const trailing = leadingTokenCharacters.exec(text.slice(caret))?.[0] ?? "";
  return { start: dollar, end: caret + trailing.length, query };
}
