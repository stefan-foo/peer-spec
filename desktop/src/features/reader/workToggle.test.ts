// @vitest-environment happy-dom
/**
 * The renderer's toggle for an agent's work steps: content carries no buttons, so the renderer makes the
 * running line and the name-line metadata keyboard-reachable toggles, remembers the opened ones across
 * renders of one document, and ticks the running clock itself.
 */
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import purifySource from "../../../../vendor/renderer/vendor/dompurify.js?raw";
import viewportSource from "../../../../renderer/diagram-viewport.js?raw";
import bridgeSource from "../../../../renderer/host-bridge.js?raw";
import rendererSource from "../../../../renderer/renderer.js?raw";
import rendererProtocol from "../../../../renderer/protocol.json";

type RendererWindow = Window & {
  peerSpecProtocol?: unknown;
  peerSpecHost?: unknown;
  peerSpecRender: (
    markup: string,
    generation: string,
    markers: object,
    preservePosition?: boolean,
  ) => Promise<unknown>;
};

const rendererWindow = window as unknown as RendererWindow;

beforeAll(() => {
  document.body.innerHTML = '<main id="document"></main>';
  rendererWindow.peerSpecProtocol = rendererProtocol;
  rendererWindow.peerSpecHost = {
    post: () => undefined,
    assetURL: () => "asset:",
    documentURL: () => "document:",
    citationURL: () => "citation:",
  };
  (0, eval)(purifySource);
  (0, eval)(bridgeSource);
  (0, eval)(viewportSource);
  (0, eval)(rendererSource);
});

afterEach(() => {
  vi.useRealTimers();
});

const steps =
  '<ol class="discussion-work-steps"><li><span class="work-verb">Read</span><code>a.md</code></li></ol>';
const article = (inner: string) =>
  `<article class="discussion-message is-agent"><div class="discussion-bubble">${inner}</div></article>`;
const running = (clock: string) =>
  article(
    `<header><strong>Agent</strong></header>` +
      `<div class="discussion-message-body"><div class="discussion-work is-running" id="work-r1"><p class="discussion-work-summary"><span class="discussion-work-toggle">Cooking… ${clock}</span></p>${steps}</div></div>`,
  );
const settled = article(
  `<header><strong>Agent</strong><span class="discussion-message-meta discussion-work-toggle">gpt · 1m 12s</span></header>` +
    `<div class="discussion-message-body"><div class="discussion-work" id="work-r1">${steps}</div></div>`,
);
const transcript = (message: string) => `\n<section class="discussion-transcript">${message}</section>`;
const toggle = () => document.querySelector<HTMLElement>(".discussion-work-toggle");
const work = () => document.querySelector(".discussion-work");

describe("an agent's work toggle", () => {
  it("makes the running line a keyboard toggle that opens the steps and stays open across renders", async () => {
    await rendererWindow.peerSpecRender(transcript(running("")), "discussion-1", {});
    expect(toggle()?.getAttribute("role")).toBe("button");
    expect(toggle()?.closest(".discussion-work-summary")).not.toBeNull();
    expect(toggle()?.closest("header")).toBeNull();
    expect(toggle()?.tabIndex).toBe(0);
    expect(toggle()?.getAttribute("aria-expanded")).toBe("false");
    toggle()?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    toggle()?.focus();
    expect(toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(work()?.classList.contains("is-expanded")).toBe(true);
    // The next step arrives: the transcript is drawn again and stays open.
    await rendererWindow.peerSpecRender(transcript(running("")), "discussion-1b", {}, true);
    expect(toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(document.activeElement).toBe(toggle());
    // Settled, the same message's name-line metadata toggles the same steps.
    await rendererWindow.peerSpecRender(transcript(settled), "discussion-1c", {}, true);
    expect(toggle()?.getAttribute("aria-expanded")).toBe("true");
    expect(toggle()?.closest("header")).not.toBeNull();
    expect(toggle()?.closest(".discussion-work-summary")).toBeNull();
    expect(document.activeElement).toBe(toggle());
    toggle()?.click();
    expect(toggle()?.getAttribute("aria-expanded")).toBe("false");
    expect(work()?.classList.contains("is-expanded")).toBe(false);
    // Another discussion starts folded.
    toggle()?.click();
    await rendererWindow.peerSpecRender(transcript(settled), "discussion-2", {}, false);
    expect(toggle()?.getAttribute("aria-expanded")).toBe("false");
  });

  it("folds a streamed interim response with the disclosure below the name even before steps arrive", async () => {
    const markup = running("").replace(
      steps,
      '<ol class="discussion-work-steps"></ol><p class="discussion-work-interim">Inspecting the workspace.</p>',
    );
    await rendererWindow.peerSpecRender(transcript(markup), "interim-1", {});
    expect(toggle()?.closest(".discussion-work-summary")).not.toBeNull();
    expect(toggle()?.getAttribute("aria-expanded")).toBe("false");
    expect(work()?.querySelector(".discussion-work-interim")?.textContent).toBe("Inspecting the workspace.");
    toggle()?.click();
    expect(work()?.classList.contains("is-expanded")).toBe(true);
    await rendererWindow.peerSpecRender(
      transcript(markup.replace("workspace.", "workspace. Reading files.")),
      "interim-2",
      {},
      true,
    );
    expect(toggle()?.getAttribute("aria-expanded")).toBe("true");
    toggle()?.dispatchEvent(new KeyboardEvent("keydown", { key: " ", bubbles: true, cancelable: true }));
    expect(work()?.classList.contains("is-expanded")).toBe(false);
  });

  it("does not treat hovering or focusing an unposted own or peer turn as a posted message", async () => {
    const root = document.getElementById("document");
    if (root === null) throw new Error("Missing document root");
    // WebKit refuses a trailing #; happy-dom can accept it, so check that none is constructed.
    const selectors = vi.spyOn(root, "querySelector");
    try {
      for (const name of ["Agent", "Ana's agent"]) {
        const markup = transcript(running("").replace("<strong>Agent</strong>", `<strong>${name}</strong>`));
        await rendererWindow.peerSpecRender(markup, "hover-1", {});
        const message = root.querySelector("article");
        message?.dispatchEvent(new Event("pointerenter"));
        message
          ?.querySelector(".discussion-work-toggle")
          ?.dispatchEvent(new Event("focusin", { bubbles: true }));
        await expect(rendererWindow.peerSpecRender(markup, "hover-2", {}, true)).resolves.toBeDefined();
      }
      expect(selectors.mock.calls.some(([selector]) => selector.endsWith("#"))).toBe(false);
    } finally {
      selectors.mockRestore();
    }
  });

  it("ticks the running clock from its start without another render", async () => {
    vi.useFakeTimers({ now: Date.parse("2026-10-05T10:00:42Z") });
    const clock = '<time class="discussion-work-clock" datetime="2026-10-05T10:00:00.000Z"></time>';
    await rendererWindow.peerSpecRender(transcript(running(clock)), "discussion-3", {});
    const text = () => document.querySelector(".discussion-work-clock")?.textContent;
    expect(text()).toBe("0:42");
    vi.advanceTimersByTime(3000);
    expect(text()).toBe("0:45");
  });
});
