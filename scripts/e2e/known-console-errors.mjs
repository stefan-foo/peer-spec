// Console errors the scenarios report but do not fail on, each a recorded defect with its cause.
// Remove an entry as soon as its defect is fixed; any other console error fails the scenario.

export const KNOWN_CONSOLE_ERRORS = [
  {
    pattern: /Applying inline style violates the following Content Security Policy directive 'style-src 'self''.*\(http:\/\/tauri\.localhost\/:\d+\)/,
    reason:
      "Tauri's Isolation pattern script appends a <style> hiding #__tauri_isolation__; the main window CSP (style-src 'self') blocks it (seen 2026-10-08).",
  },
];

/** The entry that explains `error`, or undefined. */
export function knownConsoleError(error) {
  return KNOWN_CONSOLE_ERRORS.find((known) => known.pattern.test(error));
}
