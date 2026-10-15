/**
 * Completion tokens around the caret (`conversations-review.md` §7, `SkillCompletionToken`; SPEC-018
 * design §4.2): a trigger character, then letters, digits and `-_:./`. `$` (skills), `@` (who to
 * address) and `#` (references, §10) start the text or follow whitespace (`@` and `#` also an
 * opening parenthesis); `/` (an agent command) only starts the message. The characters after the caret that continue the token are
 * replaced too. Ranges are UTF-16 code units, the textarea's coordinates.
 */
export interface SkillToken {
  /** Where the trigger is. */
  start: number;
  /** After the last character the completion replaces. */
  end: number;
  /** What was typed after the trigger, up to the caret. */
  query: string;
}

/** The characters that open a completion list; each has its source in `completion.ts`. */
export type CompletionTrigger = "$" | "@" | "/" | "#";

/** A token and the list it opens. */
export interface CompletionToken extends SkillToken {
  trigger: CompletionTrigger;
}

const tokenCharacters = /^[\p{L}\p{M}\p{N}\-_:./]*$/u;
const leadingTokenCharacters = /^[\p{L}\p{M}\p{N}\-_:./]*/u;

/** Whether `trigger` may open a list at `index` of `text`. */
function opensAt(trigger: CompletionTrigger, text: string, index: number): boolean {
  if (index === 0) return true;
  if (trigger === "/") return false;
  const before = text.charAt(index - 1);
  return /\s/u.test(before) || ((trigger === "@" || trigger === "#") && before === "(");
}

/**
 * The token at `caret` (a collapsed selection) for one of `triggers`, or `null` when the caret is
 * not in one. The trigger nearest the caret wins.
 */
export function findCompletionToken(
  text: string,
  caret: number,
  triggers: ReadonlyArray<CompletionTrigger>,
): CompletionToken | null {
  if (caret < 0 || caret > text.length) return null;
  const before = text.slice(0, caret);
  // `/` and `.` also continue a `$` token, so a nearer trigger that cannot open yields to a farther one.
  const candidates = triggers
    .map((trigger) => ({ trigger, index: before.lastIndexOf(trigger) }))
    .filter(({ index }) => index >= 0)
    .sort((a, b) => b.index - a.index);
  for (const { trigger, index } of candidates) {
    const query = before.slice(index + 1);
    if (!opensAt(trigger, text, index) || !tokenCharacters.test(query)) continue;
    const trailing = leadingTokenCharacters.exec(text.slice(caret))?.[0] ?? "";
    return { trigger, start: index, end: caret + trailing.length, query };
  }
  return null;
}

/** The skill token at `caret` (a collapsed selection), or `null` when the caret is not in one. */
export function findSkillToken(text: string, caret: number): SkillToken | null {
  const token = findCompletionToken(text, caret, ["$"]);
  return token === null ? null : { start: token.start, end: token.end, query: token.query };
}
