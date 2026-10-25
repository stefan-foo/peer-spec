// Console errors the scenarios report but do not fail on, each a recorded defect with its cause.
// Remove an entry as soon as its defect is fixed; any other console error fails the scenario.

export const KNOWN_CONSOLE_ERRORS = [
  {
    // Not a defect: the `design-view` fixture breaks its policy on purpose (a blocked fetch, a file
    // above the project, a skipped folder, a script navigation), and the browser logs each refusal
    // as an error of the design's frame. The scenario checks the app's own list of them.
    pattern: /peerspec-design|Content Security Policy|api\.example\.com|net::ERR_(BLOCKED|FAILED|ABORTED|NAME_NOT_RESOLVED|INTERNET_DISCONNECTED)/,
    reason: "the design-view fixture refuses its own requests on purpose (SPEC-024 T1.5)",
  },
  {
    // Chromium logs this in the window's console each time a document is created in a frame whose
    // sandbox has no `allow-scripts`: the design frame of an untrusted project (D24). The engine
    // refuses a script on purpose, so the message is expected; which script it names (the log
    // points at the app bundle) is not established, and T1.4 should look at it.
    pattern: /Blocked script execution in 'about:blank' because the document's frame is sandboxed/,
    reason: "the empty sandbox of an untrusted design's frame refuses scripts (SPEC-024 T1.5)",
  },
];

/** The entry that explains `error`, or undefined. */
export function knownConsoleError(error) {
  return KNOWN_CONSOLE_ERRORS.find((known) => known.pattern.test(error));
}
