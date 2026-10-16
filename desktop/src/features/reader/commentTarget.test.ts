import { describe, expect, it } from "vitest";

import { composerPlacement } from "./CommentComposer";
import { parseCommentTarget, parsePointerMode, pointerModeOfKey, recipientOf } from "./commentTarget";

const frame = { width: 800, height: 4000 };

describe("comment targets", () => {
  it("reads a target into a rendered selection placed in the scroll content", () => {
    const target = parseCommentTarget(
      {
        generation: "3",
        mode: "ask",
        kind: "word",
        selection: { startSpan: 4, startOffset: 2, endSpan: 4, endOffset: 7 },
        geometry: { x: 0.25, y: 0.5, width: 0.05, height: 0.005 },
      },
      frame,
    );
    expect(target).toEqual({
      mode: "ask",
      kind: "word",
      selection: { start_span: 4, start_offset: 2, end_span: 4, end_offset: 7 },
      rect: { left: 200, top: 2000, width: 40, height: 20, frameWidth: 800 },
    });
  });

  it("refuses a target of an unknown mode or kind, and keeps an unmeasured one without a rectangle", () => {
    const payload = {
      mode: "comment",
      kind: "element",
      selection: { startSpan: 1, startOffset: 0, endSpan: 3, endOffset: 12 },
      geometry: null,
    };
    expect(parseCommentTarget(payload, frame)?.rect).toBeNull();
    expect(parseCommentTarget({ ...payload, mode: "agent" }, frame)).toBeNull();
    expect(parseCommentTarget({ ...payload, kind: "block" }, frame)).toBeNull();
  });

  it("maps keys and modes: C to Chat and A to your agent; E is no mode (SPEC-020 D3)", () => {
    expect(["c", "A", "e", "x", "Escape"].map(pointerModeOfKey)).toEqual([
      "comment",
      "ask",
      null,
      null,
      null,
    ]);
    expect(recipientOf("comment")).toEqual({ kind: "chat" });
    expect(recipientOf("ask")).toEqual({ kind: "own_agent" });
    expect(parsePointerMode("edit")).toBeUndefined();
  });

  it("places the composer under its target and keeps it inside the frame", () => {
    const rect = { left: 600, top: 100, width: 30, height: 18, frameWidth: 800 };
    expect(composerPlacement(rect)).toEqual({ left: 372, top: 126, width: 420 });
    expect(composerPlacement({ ...rect, left: 20, frameWidth: 300 })).toEqual({
      left: 8,
      top: 126,
      width: 284,
    });
  });
});
