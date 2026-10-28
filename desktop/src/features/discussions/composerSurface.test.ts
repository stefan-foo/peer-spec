// @vitest-environment happy-dom
import { readFileSync } from "node:fs";

import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { query } from "../../components/mountForTest";

const composerStyles = readFileSync("src/features/composer/composer.css", "utf8");
const discussionStyles = readFileSync("src/features/discussions/discussions.css", "utf8");

describe("thread composer surface", () => {
  let stylesheet: HTMLStyleElement;
  let panel: HTMLDivElement;

  beforeEach(() => {
    stylesheet = document.createElement("style");
    stylesheet.textContent = `${composerStyles}\n${discussionStyles}`;
    document.head.append(stylesheet);
    panel = document.createElement("div");
    panel.className = "discussions-panel-thread";
    panel.innerHTML = `
      <div class="discussion-thread" data-presentation="pane">
        <div class="composer" data-presentation="thread">
          <div class="composer-box">
            <div class="composer-field"><textarea class="composer-input"></textarea></div>
            <div class="composer-controls"></div>
          </div>
        </div>
      </div>`;
    document.body.append(panel);
  });

  afterEach(() => {
    stylesheet.remove();
    panel.remove();
  });

  it.each([
    ["light", "rgb(255, 255, 255)", "rgb(245, 246, 248)"],
    ["dark", "rgb(27, 28, 31)", "rgb(34, 35, 39)"],
  ])(
    "keeps the input and its surrounding composer padding one color in %s appearance",
    (_, paper, chrome) => {
      panel.style.setProperty("--color-content", paper);
      panel.style.setProperty("--surface-chrome", chrome);
      const composer = query(panel, ".composer");
      const box = query(panel, ".composer-box");

      expect(getComputedStyle(composer).backgroundColor).toBe(paper);
      expect(getComputedStyle(box).backgroundColor).toBe(paper);
    },
  );
});
