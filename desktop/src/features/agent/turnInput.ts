import { pluralize } from "../../components";
import type { AgentRunInput } from "../../generated/bindings";

/** The approximate number of tokens in `characters` characters: four characters to a token, rounded up. */
export function approximateTokens(characters: number): number {
  return Math.ceil(characters / 4);
}

/** "≈ 12 tokens": the size of a text of `characters` characters, which is an estimate and says so. */
export function tokenLabel(characters: number): string {
  return `≈ ${pluralize(approximateTokens(characters), "token")}`;
}

/**
 * The approximate size of everything a run's agent received. An entry counts by its UTF-8 bytes,
 * which the core reports for untrusted entries whose text is not loaded; for text that is not
 * ASCII this reads a little high.
 */
export function inputTokenLabel(input: AgentRunInput): string {
  const entryBytes = input.entries.reduce((total, entry) => total + entry.bytes, 0);
  return tokenLabel(input.instructions.length + input.prompt.length + entryBytes);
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
