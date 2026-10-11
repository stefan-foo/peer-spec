// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { installInputModality } from "./inputModality";

describe("installInputModality", () => {
  it("follows the last pointer press or key press and stops when removed", () => {
    const root = document.documentElement;
    const remove = installInputModality(root, window);
    expect(root.dataset["inputModality"]).toBe("keyboard");

    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(root.dataset["inputModality"]).toBe("pointer");

    // A modifier alone moves no focus, so it does not end the pointer's turn.
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control" }));
    expect(root.dataset["inputModality"]).toBe("pointer");
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(root.dataset["inputModality"]).toBe("keyboard");

    remove();
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(root.dataset["inputModality"]).toBe("keyboard");
  });
});
