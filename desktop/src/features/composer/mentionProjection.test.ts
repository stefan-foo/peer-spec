import { describe, expect, it } from "vitest";

import type { LocatedSkillMention } from "../../generated/bindings";
import {
  editProjectionAt,
  mentionAt,
  projectBody,
  replaceRange,
  sourceOf,
  sourceOfRange,
} from "./mentionProjection";

const link = "[$review](<%2Fskills%2Freview%2FSKILL.md#peer-skill=" + "a".repeat(64) + ">)";

/** What the core's `locate_skill_mentions` returns for `prefix + link + rest`. */
function located(prefix: string): LocatedSkillMention {
  return {
    name: "review",
    path: "/skills/review/SKILL.md",
    digest: "a".repeat(64),
    start_utf8: prefix.length,
    end_utf8: prefix.length + link.length,
    start_utf16: prefix.length,
    end_utf16: prefix.length + link.length,
  };
}

describe("mention projection", () => {
  const body = `Please use ${link} on this.`;
  const shown = projectBody(body, [located("Please use ")]);

  it("shows a mention as its name and serializes it back to the canonical link", () => {
    expect(shown.text).toBe("Please use $review on this.");
    expect(shown.mentions).toEqual([{ start: 11, end: 18, source: link, path: "/skills/review/SKILL.md" }]);
    expect(sourceOf(shown)).toBe(body);
  });

  it("keeps a mention through edits before and after it", () => {
    const before = editProjectionAt(shown, "Please, please use $review on this.").projection;
    expect(before.mentions[0]).toMatchObject({ start: 19, end: 26 });
    expect(sourceOf(before)).toBe(`Please, please use ${link} on this.`);
    const after = editProjectionAt(shown, "Please use $review on this, now.").projection;
    expect(sourceOf(after)).toBe(`Please use ${link} on this, now.`);
  });

  it("turns a mention the edit touches into ordinary text", () => {
    const edited = editProjectionAt(shown, "Please use $xreview on this.").projection;
    expect(edited.mentions).toEqual([]);
    expect(sourceOf(edited)).toBe("Please use $xreview on this.");
    expect(editProjectionAt(shown, "Please use $rview on this.").projection.mentions).toEqual([]);
    // Text typed right after the name is its own plain text; the name stays intact.
    expect(sourceOf(editProjectionAt(shown, "Please use $reviews on this.").projection)).toBe(
      `Please use ${link}s on this.`,
    );
  });

  it("uses the caret to place an edit that repeats a character", () => {
    // A `w` typed before the last letter of `$review` is inside the name, but the two texts alone
    // read as a `w` typed after it.
    const typed = "Please use $revieww on this.";
    expect(editProjectionAt(shown, typed).projection.mentions).toHaveLength(1);
    expect(editProjectionAt(shown, typed, 18).projection.mentions).toEqual([]);
    // A `w` typed after the name is still its own text.
    expect(editProjectionAt(shown, typed, 19).projection.mentions).toHaveLength(1);
  });

  it("falls back to comparing the texts when the caret does not fit the edit", () => {
    const corrected = editProjectionAt(shown, "Please use $review on thus.", 5).projection;
    expect(corrected.mentions).toHaveLength(1);
    expect(sourceOf(corrected)).toBe(`Please use ${link} on thus.`);
  });

  it("copies the canonical link only for a mention the selection covers", () => {
    expect(sourceOfRange(shown, 7, 21)).toBe(`use ${link} on`);
    expect(sourceOfRange(shown, 11, 14)).toBe("$re");
  });

  it("inserts a selected skill or a pasted selection at a range", () => {
    const start = projectBody("", []);
    const inserted = replaceRange(start, 0, 0, projectBody(`${link} `, [located("")]));
    expect(inserted.text).toBe("$review ");
    expect(sourceOf(inserted)).toBe(`${link} `);
    const replaced = replaceRange(shown, 7, 11, { text: "", mentions: [] });
    expect(replaced.text).toBe("Please $review on this.");
    expect(mentionAt(replaced, 8)?.start).toBe(7);
    expect(mentionAt(replaced, 3)).toBeUndefined();
  });

  it("counts UTF-16 code units, so a surrogate pair before a mention does not shift it", () => {
    const text = "\u{1F600} ";
    const located16: LocatedSkillMention = { ...located(text), start_utf16: 3, end_utf16: 3 + link.length };
    const projected = projectBody(text + link, [located16]);
    expect(projected.text).toBe("\u{1F600} $review");
    expect(projected.mentions[0]).toMatchObject({ start: 3, end: 10 });
  });
});
