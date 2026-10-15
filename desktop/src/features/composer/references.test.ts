import { describe, expect, it } from "vitest";

import type { LocatedSpecReference, ReferenceCandidate } from "../../generated/bindings";
import { emptyListText, itemPresentation } from "./completion";
import {
  editProjectionAt,
  emptyProjection,
  insertionForReference,
  projectBody,
  replaceRange,
  sourceOf,
} from "./mentionProjection";
import { findCompletionToken } from "./skillToken";

/** `#` references in the message box (SPEC-018 §10, REQ-121): the trigger, the rows and the chip. */
const candidate: ReferenceCandidate = {
  kind: "requirement",
  source: "[#REQ-012](peer-ref:requirement/REQ-012)",
  label: "#REQ-012",
  name: "REQ-012",
  title: "Retries",
  path: "requirements.md",
};

describe("# references", () => {
  it("opens the list at the start, after whitespace or an opening parenthesis, not inside a word", () => {
    const triggers = ["$", "@", "/", "#"] as const;
    expect(findCompletionToken("check #REQ-0", 12, triggers)).toEqual({
      trigger: "#",
      start: 6,
      end: 12,
      query: "REQ-0",
    });
    expect(findCompletionToken("#", 1, triggers)?.trigger).toBe("#");
    expect(findCompletionToken("(#de", 4, triggers)?.query).toBe("de");
    expect(findCompletionToken("issue#12", 8, triggers)).toBeNull();
  });

  it("shows a requirement's ID, its document and its title, and says when nothing matches", () => {
    expect(itemPresentation({ kind: "reference", reference: candidate })).toEqual({
      name: "REQ-012",
      note: "requirements.md",
      description: "Retries",
      title: "requirements.md",
      unavailable: null,
    });
    expect(
      itemPresentation({
        kind: "reference",
        reference: { ...candidate, kind: "file", name: "design.md", title: "" },
      }).description,
    ).toBe("File");
    expect(emptyListText("#", false)).toBe("No matching references");
  });

  it("inserts a chosen reference as a chip that saves its canonical link and goes whole when edited", () => {
    const typed = { text: "check #REQ-0", mentions: [] };
    const inserted = replaceRange(typed, 6, 12, insertionForReference(candidate));
    expect(inserted.text).toBe("check #REQ-012 ");
    expect(sourceOf(inserted)).toBe(`check ${candidate.source} `);
    // Backspace inside the chip removes all of it, as for an agent or person token.
    const edited = editProjectionAt(inserted, "check #REQ-01 ", 13);
    expect(edited.projection.text).toBe("check  ");
    expect(edited.projection.mentions).toEqual([]);
    expect(edited.caret).toBe(6);
  });

  it("shows a saved reference as its words", () => {
    const body = `See ${candidate.source}.`;
    const located: LocatedSpecReference = {
      kind: "requirement",
      label: "#REQ-012",
      passage: null,
      start_utf8: 4,
      end_utf8: 4 + candidate.source.length,
      start_utf16: 4,
      end_utf16: 4 + candidate.source.length,
    };
    const shown = projectBody(body, [], [], [located]);
    expect(shown.text).toBe("See #REQ-012.");
    expect(shown.mentions[0]).toMatchObject({ reference: "requirement", path: "Requirement REQ-012" });
    expect(sourceOf(shown)).toBe(body);
    expect(projectBody("", [])).toEqual(emptyProjection);
  });

  it("shows a passage reference as its first words, with the whole passage as its tooltip", () => {
    const passage: ReferenceCandidate = {
      kind: "passage",
      source: "[#retries stop on a hard…](peer-ref:passage/design.md?text=x&before=&after=)",
      label: "#retries stop on a hard…",
      name: "retries stop on a hard…",
      title: "retries stop on a hard failure after three attempts",
      path: "design.md",
    };
    const inserted = insertionForReference(passage);
    expect(inserted.text).toBe("#retries stop on a hard… ");
    expect(inserted.mentions[0]).toMatchObject({ reference: "passage", path: passage.title });
    const body = `See ${passage.source}`;
    const shown = projectBody(
      body,
      [],
      [],
      [
        {
          kind: "passage",
          label: passage.label,
          passage: passage.title,
          start_utf8: 4,
          end_utf8: body.length,
          start_utf16: 4,
          end_utf16: body.length,
        },
      ],
    );
    expect(shown.text).toBe(`See ${passage.label}`);
    expect(shown.mentions[0]?.path).toBe(passage.title);
    expect(sourceOf(shown)).toBe(body);
  });
});
