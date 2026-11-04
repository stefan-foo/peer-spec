import { describe, expect, it } from "vitest";

import { shortModelName } from "./modelLabel";

describe("shortModelName", () => {
  it("drops a vendor word when the family already names the vendor", () => {
    expect(shortModelName("Claude Opus 5.5")).toBe("Opus 5.5");
    expect(shortModelName("Anthropic Claude Opus 5.5")).toBe("Opus 5.5");
    expect(shortModelName("Google Gemini 3 Pro")).toBe("Gemini 3 Pro");
    expect(shortModelName("OpenAI GPT-5.5")).toBe("GPT-5.5");
  });

  it("keeps names that are already short or whose vendor word is not followed by its family", () => {
    expect(shortModelName("Opus 5.5")).toBe("Opus 5.5");
    expect(shortModelName("GPT-5.5 Codex")).toBe("GPT-5.5 Codex");
    expect(shortModelName("Claude")).toBe("Claude");
    expect(shortModelName("Google Cloud Model")).toBe("Google Cloud Model");
    expect(shortModelName("Default (recommended)")).toBe("Default (recommended)");
  });
});
