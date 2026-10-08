// Console errors the scenarios report but do not fail on, each a recorded defect with its cause.
// Remove an entry as soon as its defect is fixed; any other console error fails the scenario.

export const KNOWN_CONSOLE_ERRORS = [];

/** The entry that explains `error`, or undefined. */
export function knownConsoleError(error) {
  return KNOWN_CONSOLE_ERRORS.find((known) => known.pattern.test(error));
}
