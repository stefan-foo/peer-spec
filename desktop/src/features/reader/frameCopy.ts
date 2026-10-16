/**
 * Copy requests of the content frame (renderer messages `copyCode` and `copyMessage`), and the
 * discussion's Copy as Markdown. The sandboxed frame cannot write the clipboard, so the surface that
 * hosts it does, and answers the frame with `copyFinished` so its Copy button says Copied, or that
 * copying failed. This module only writes the text; where it comes from (a code block's text from the
 * frame, a message's from its discussion, a discussion's export from the core) is the caller's.
 */
import { writeClipboardText } from "../../ipc/clipboard";
import { describeFailure } from "../../ipc/host";

/** What the person copied: a code block, a message of a discussion transcript, or a whole discussion. */
export type FrameCopyKind = "code" | "message" | "discussion";

/**
 * Writes the text `source` resolves to on the clipboard with `write`. Resolves to `null` once the
 * clipboard holds it, or to the sentence that says why copying failed, from either step.
 */
export function copyFrameText(
  kind: FrameCopyKind,
  source: Promise<string>,
  write: (text: string) => Promise<void> = writeClipboardText,
): Promise<string | null> {
  return source
    .then(write)
    .then(() => null)
    .catch((error: unknown) =>
      error instanceof Error && error.name === "NotAllowedError"
        ? `The clipboard could not accept this ${kind}.`
        : `The ${kind} could not be copied: ${describeFailure(error)}`,
    );
}
