// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import styles from "./discussions.css?raw";
import type { RowAgentStatusTone } from "./rowAgentStatus";

describe("discussion row status presentation", () => {
  let stylesheet: HTMLStyleElement;
  let status: HTMLSpanElement;

  beforeEach(() => {
    stylesheet = document.createElement("style");
    stylesheet.textContent = styles;
    document.head.append(stylesheet);
    status = document.createElement("span");
    status.className = "discussion-row-status";
    status.style.setProperty("--radius-round", "50%");
    status.style.setProperty("--space-2-5", "6px");
    status.style.setProperty("--surface-selected", "rgb(20, 30, 50)");
    document.body.append(status);
  });

  afterEach(() => {
    stylesheet.remove();
    status.remove();
  });

  it.each<RowAgentStatusTone>(["working", "attention", "review", "error", "queued"])(
    "shows %s status as text without a pill",
    (tone) => {
      status.dataset.tone = tone;
      const style = getComputedStyle(status);
      expect(["", "transparent", "rgba(0, 0, 0, 0)"]).toContain(style.backgroundColor);
      expect(["", "0px"]).toContain(style.borderRadius);
      expect(["", "0px"]).toContain(style.paddingLeft);
      expect(["", "0px"]).toContain(style.paddingRight);
    },
  );
});
