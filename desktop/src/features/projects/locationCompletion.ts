/**
 * What Tab does in a specification-location field, from the folders the core offered
 * (`complete_project_location`): one candidate completes it; several complete their shared
 * prefix first, and once nothing more is shared they open as choices (the native field's
 * behaviour, `projects.md` section 8).
 */
export type Completion =
  { kind: "none" } | { kind: "complete"; value: string } | { kind: "choose"; choices: readonly string[] };

/** The longest prefix every candidate starts with. */
export function sharedPrefix(candidates: readonly string[]): string {
  const [first, ...rest] = candidates;
  if (first === undefined) {
    return "";
  }
  let length = first.length;
  for (const candidate of rest) {
    let shared = 0;
    while (shared < length && candidate[shared] === first[shared]) {
      shared += 1;
    }
    length = shared;
  }
  return first.slice(0, length);
}

/** The outcome of Tab for `value` given the core's `candidates`. */
export function completionFor(value: string, candidates: readonly string[]): Completion {
  const [only, ...others] = candidates;
  if (only === undefined) {
    return { kind: "none" };
  }
  if (others.length === 0) {
    return { kind: "complete", value: only };
  }
  const shared = sharedPrefix(candidates);
  return shared.length > value.length
    ? { kind: "complete", value: shared }
    : { kind: "choose", choices: candidates };
}
