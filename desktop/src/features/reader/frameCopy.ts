/**
 * Copy requests of the content frame (renderer messages `copyCode` and `copyMessage`). The sandboxed
 * frame cannot write the clipboard, so the surface that hosts it does, and answers the frame with
 * `copyFinished` so its Copy button says Copied, or that copying failed. This module only writes the
 * text; where it comes from (a code block's text from the frame, a message's from its discussion) is
 * the caller's.
 */
import { describeFailure } from "../../ipc/host";

/** What the person copied: a code block, or a message of a discussion transcript. */
export type FrameCopyKind = "code" | "message";

/**
 * Writes the text `source` resolves to on the clipboard with `write`. Resolves to `null` once the
 * clipboard holds it, or to the sentence that says why copying failed, from either step.
 */
export function copyFrameText(
  kind: FrameCopyKind,
  source: Promise<string>,
  write: (text: string) => Promise<void> = (text) => navigator.clipboard.writeText(text),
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
