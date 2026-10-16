import { pluralize } from "../../components";

/**
 * "≈ 12 tokens": the size of a text of `bytes` UTF-8 bytes (as the core counts it), at four bytes
 * to a token rounded up. It is an estimate and says so; for text that is not ASCII it reads a
 * little high.
 */
export function tokenLabel(bytes: number): string {
  return `≈ ${pluralize(Math.ceil(bytes / 4), "token")}`;
}

/** A named block of what an agent received, for copying. */
export interface InputBlock {
  name: string;
  text: string;
}

/** The blocks as one text, each under its name, for the clipboard. */
export function copyText(blocks: readonly InputBlock[]): string {
  return blocks.map((block) => `## ${block.name}\n\n${block.text}`).join("\n\n");
}
