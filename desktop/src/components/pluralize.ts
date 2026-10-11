/** `count` with its noun: "1 discussion", "2 discussions". `plural` defaults to `singular` plus "s". */
export function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return `${String(count)} ${count === 1 ? singular : plural}`;
}
