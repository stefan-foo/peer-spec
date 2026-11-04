/**
 * The vendor words a model name may start with, each with the model families that identify the
 * vendor on their own. A vendor word is dropped only when one of its families follows, so
 * "Google Gemini 3 Pro" becomes "Gemini 3 Pro" while "Google Cloud Model" stays whole.
 */
const vendorFamilies: ReadonlyArray<readonly [vendor: string, family: RegExp]> = [
  ["Anthropic", /^(Claude|Opus|Sonnet|Haiku)\b/i],
  ["Claude", /^(Opus|Sonnet|Haiku)\b/i],
  ["Google", /^(Gemini|Gemma)\b/i],
  ["OpenAI", /^(GPT|Codex|o\d)/i],
  ["Meta", /^Llama\b/i],
  ["xAI", /^Grok\b/i],
];

/**
 * The family name of a model for a narrow composer: the display name without the vendor word its
 * family already identifies ("Claude Opus 5.5" is "Opus 5.5", "Anthropic Claude Opus 5.5" too).
 * A name without such a vendor word comes back unchanged ("GPT-5.5", "Opus 5.5"). The full name
 * stays in the tooltip, the accessible name and the model menu.
 */
export function shortModelName(displayName: string): string {
  let name = displayName.trim();
  for (let more = true; more;) {
    more = false;
    for (const [vendor, family] of vendorFamilies) {
      const rest = name.slice(vendor.length).trimStart();
      if (name.toLowerCase().startsWith(`${vendor.toLowerCase()} `) && family.test(rest)) {
        name = rest;
        more = true;
        break;
      }
    }
  }
  return name;
}
