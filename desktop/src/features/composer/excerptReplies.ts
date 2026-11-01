import type { ExcerptReply } from "../../generated/bindings";

/** Excerpt replies one message holds at most (the core enforces it too, SPEC-033 REQ-251.2). */
export const maximumExcerptReplies = 20;

/** The text of a selection that Reply takes at most (REQ-249.3); the renderer reports longer ones as too long. */
export const maximumExcerptCharacters = 4000;

/**
 * The excerpt replies as Markdown for Copy (REQ-252.4), each as a quote of its excerpt followed by its
 * note and a blank line, exactly as the core writes them in the exported discussion
 * (`excerpt_replies::markdown`), so the message text can follow.
 */
export function excerptRepliesMarkdown(replies: readonly ExcerptReply[]): string {
  return replies
    .map(({ excerpt, note }) => {
      const quoted = excerpt
        .split(/\r?\n/u)
        .map((line) => `> ${line}\n`)
        .join("");
      const trimmed = note.trimEnd();
      return `${quoted}\n${trimmed === "" ? "" : `${trimmed}\n\n`}`;
    })
    .join("");
}

/** Why Reply cannot add another excerpt: the message holds the most it can, or `null`. */
export function replyLimitReason(count: number): string | null {
  return count >= maximumExcerptReplies
    ? `A message can quote at most ${String(maximumExcerptReplies)} excerpts`
    : null;
}
