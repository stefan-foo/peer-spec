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
    // Not a defect (SPEC-024 T1.4): the script refused is the CEF runtime's own document-start
    // script, which `tauri-runtime-cef` registers for every new document of the window with
    // `Page.addScriptToEvaluateOnNewDocument` (`webview.rs`, `register_initialization_scripts`).
    // A frame's first document is the initial `about:blank`; in the design frame of an untrusted
    // project (an empty sandbox, D24) the engine refuses to run that script there and logs it. The
    // log points at the app bundle because the bundle created the iframe. Nothing of the design
    // runs, and the runtime's script would do nothing in a sandboxed subframe either. The same script
    // is refused in an option card's preview (`about:srcdoc` in an empty sandbox, SPEC-034 D10).
    pattern: /Blocked script execution in 'about:(blank|srcdoc)' because the document's frame is sandboxed/,
    reason: "the runtime's document-start script refused in an empty sandbox: an untrusted design (SPEC-024 T1.4) or an option preview (SPEC-034 D10)",
  },
];

/** The entry that explains `error`, or undefined. */
export function knownConsoleError(error) {
  return KNOWN_CONSOLE_ERRORS.find((known) => known.pattern.test(error));
}
