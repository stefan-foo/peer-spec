// @vitest-environment happy-dom
/**
 * Behaviour of the shared renderer (`renderer/`, also used by the native macOS app) that depends
 * neither on an engine's layout, sanitizer nor CSSOM: when Mermaid loads and which diagram
 * configuration is rejected before Mermaid sees it (SPEC-008 T2.5, SCN-174). Mermaid is replaced
 * by a stub, so these tests say nothing about its output. Under happy-dom DOMPurify does not
 * sanitize (it unwraps the first node and keeps every attribute, even `onclick`) and constructed
 * style sheets yield no rules, so the attribute allowlist (S-06) and diagram style scoping (S-05)
 * are checked in browser engines instead.
 */
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import purifySource from "../../../../vendor/renderer/vendor/dompurify.js?raw";
import viewportSource from "../../../../renderer/diagram-viewport.js?raw";
import bridgeSource from "../../../../renderer/host-bridge.js?raw";
import rendererSource from "../../../../renderer/renderer.js?raw";
import rendererProtocol from "../../../../renderer/protocol.json";
import { workLineModel } from "../agent/workLineModel";
import { transcriptMarkup } from "../discussions/transcriptMarkup";

type RenderResult = { generation: number; diagrams?: number; superseded?: boolean };
type MermaidStub = {
  initialize: (configuration: unknown) => void;
  render: (id: string, definition: string) => Promise<{ svg: string }>;
};
type RendererWindow = Window & {
  peerSpecProtocol?: unknown;
  peerSpecHost?: unknown;
  mermaid?: MermaidStub;
  peerSpecRender: (
    markup: string,
    generation: string,
    markers: object,
    preservePosition?: boolean,
  ) => Promise<RenderResult>;
  peerSpecSetDiscussionMarkers: (markers: Record<string, number>, generation: string) => boolean;
  peerSpecSetDiscussionPins: (pins: object[], generation: string) => boolean;
  peerSpecSetFocusedDiscussion: (markerID: string | null) => boolean;
  peerSpecSetDiscussionTether: (enabled: boolean) => boolean;
  peerSpecSetPointerMode: (mode: string | null) => boolean;
  peerSpecPostToHost: (name: string, payload: unknown) => void;
  peerSpecCopyFinished: (copyID: number, copied: boolean) => boolean;
};

const rendererWindow = window as unknown as RendererWindow;
const mermaidPath = "vendor/mermaid.js";
let requestedScripts: HTMLScriptElement[] = [];

function runScript(source: string) {
  // The renderer scripts are classic scripts that publish globals, as in both hosts' documents.
  (0, eval)(source);
}

function documentRoot(): HTMLElement {
  const root = document.getElementById("document");
  if (!root) throw new Error("The renderer document has no root.");
  return root;
}

function render(markup: string): Promise<RenderResult> {
  // Under happy-dom DOMPurify unwraps the first node of the markup, so a line break takes that place.
  return rendererWindow.peerSpecRender(`\n${markup}`, "generation", {});
}

function diagram(definition: string): string {
  const escaped = definition.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
  return `<pre data-ps-source="0"><code class="language-mermaid">${escaped}</code></pre>`;
}

function mermaidStub(svg: (id: string) => string = (id) => `<svg id="${id}"><g></g></svg>`) {
  return {
    initialize: vi.fn(),
    // The leading line break is for happy-dom's DOMPurify, as in `render`.
    render: vi.fn((id: string) => Promise.resolve({ svg: `\n${svg(id)}` })),
  };
}

/**
 * Renders with `stub` as Mermaid. Before the first load the renderer requests the script and the
 * stub answers it; afterwards Mermaid stays defined, as in a host, and the stub replaces it.
 */
async function renderWithMermaid(markup: string, stub: MermaidStub): Promise<RenderResult> {
  if (rendererWindow.mermaid !== undefined) {
    rendererWindow.mermaid = stub;
    return render(markup);
  }
  const rendering = render(markup);
  await vi.waitFor(() => {
    if (requestedScripts.length === 0) throw new Error("Mermaid was not requested yet.");
  });
  rendererWindow.mermaid = stub;
  requestedScripts.forEach((script) => script.dispatchEvent(new Event("load")));
  return rendering;
}

beforeAll(() => {
  document.body.innerHTML = '<main id="document"></main>';
  rendererWindow.peerSpecProtocol = rendererProtocol;
  rendererWindow.peerSpecHost = {
    post: () => undefined,
    assetURL: () => "asset:",
    documentURL: () => "document:",
    citationURL: () => "citation:",
    externalURL: (reference: { url: string }) => `external:${reference.url}`,
  };
  // The scripts the renderer adds are recorded, not loaded: happy-dom has no packaged directory.
  const append = document.head.appendChild.bind(document.head);
  vi.spyOn(document.head, "appendChild").mockImplementation(<T extends Node>(node: T): T => {
    if (node instanceof HTMLScriptElement) {
      requestedScripts.push(node);
      return node;
    }
    return append(node);
  });
  runScript(purifySource);
  runScript(bridgeSource);
  runScript(viewportSource);
  runScript(rendererSource);
});

afterEach(() => {
  requestedScripts = [];
});

// The order matters: Mermaid is loaded once per renderer document, by the second test.
describe("Mermaid loading", () => {
  it("lets a found # reference chip open its document and leaves a missing one inert (SPEC-018 §10)", async () => {
    await render(
      '<p>Check <a class="peer-ref" data-ps-doc="requirements.md" data-ps-doc-fragment="md-req-012-retries" ' +
        'title="Open requirements.md">#REQ-012</a> and <span class="peer-ref is-missing">#REQ-099</span></p>',
    );
    const found = documentRoot().querySelector<HTMLAnchorElement>("a.peer-ref");
    expect(found?.getAttribute("href")).toBe("document:");
    expect(found?.textContent).toBe("#REQ-012");
    const missing = documentRoot().querySelector(".peer-ref.is-missing");
    expect(missing?.tagName).toBe("SPAN");
    expect(missing?.hasAttribute("href")).toBe(false);
  });

  // The sanitizer's rejection of a web or mail reference the core would not emit needs a real engine
  // (see above); the document-links e2e scenario checks it in the Tauri reader frame.
  it("lets a web or mail reference on a link reach the host and leaves one on another element inert", async () => {
    await render(
      '<p><a data-ps-external="https://example.com/a?b=1">web</a> <a data-ps-external="mailto:team@example.com">mail</a> ' +
        '<span data-ps-external="https://example.com">span</span></p>',
    );
    const links = Array.from(documentRoot().querySelectorAll("a"));
    expect(links.map((link) => link.getAttribute("href"))).toEqual([
      "external:https://example.com/a?b=1",
      "external:mailto:team@example.com",
    ]);
    expect(documentRoot().querySelector("span")?.hasAttribute("href")).toBe(false);
  });

  it("does not load Mermaid for a document without a diagram", async () => {
    await render(
      '<p data-ps-source="0">Plain text</p><pre><code class="language-rust">fn main() {}</code></pre>',
    );

    expect(requestedScripts).toEqual([]);
    expect(documentRoot().querySelector("p")?.textContent).toBe("Plain text");
  });

  it("loads the packaged Mermaid script once a document contains a diagram", async () => {
    const stub = mermaidStub();

    const result = await renderWithMermaid(diagram("flowchart TD\nA-->B"), stub);

    expect(requestedScripts.map((script) => script.getAttribute("src"))).toEqual([mermaidPath]);
    expect(stub.render).toHaveBeenCalledOnce();
    expect(result.diagrams).toBe(1);
  });
});

describe("Mermaid configuration (SCN-174)", () => {
  it.each([
    ["an init directive", "%%{init: {'theme': 'dark'}}%%\nflowchart TD\nA-->B"],
    [
      "an initialize directive later in the text",
      "flowchart TD\n%%{ initialize: {'securityLevel': 'loose'} }%%\nA-->B",
    ],
    [
      "front-matter config that sets themeCSS",
      "---\nconfig:\n  themeCSS: 'body { display: none }'\n---\nflowchart TD\nA-->B",
    ],
    [
      "front-matter config beside a title",
      "---\ntitle: Flow\nconfig: {securityLevel: loose}\n---\nflowchart TD\nA-->B",
    ],
  ])("rejects %s before Mermaid sees it", async (_, definition) => {
    const stub = mermaidStub();

    await renderWithMermaid(diagram(definition), stub);

    expect(documentRoot().querySelector(".diagram-error")?.textContent).toContain(
      "configuration directives are not supported",
    );
    expect(documentRoot().querySelector(".mermaid-diagram")).toBeNull();
    expect(stub.render).not.toHaveBeenCalled();
  });

  it("renders a diagram whose front matter only names a title", async () => {
    const stub = mermaidStub();

    await renderWithMermaid(diagram("---\ntitle: Order flow\n---\nflowchart TD\nA-->B"), stub);

    expect(stub.render).toHaveBeenCalledOnce();
    expect(documentRoot().querySelector(".mermaid-diagram svg")).not.toBeNull();
  });
});

describe("Rendering a document again", () => {
  it("copies a diagram rendered before instead of running Mermaid again", async () => {
    const markup = diagram("flowchart TD\nCached-->Again");
    const stub = mermaidStub();
    await renderWithMermaid(markup, stub);

    const result = await renderWithMermaid(markup, stub);

    expect(stub.render).toHaveBeenCalledOnce();
    expect(result.diagrams).toBe(1);
    expect(documentRoot().querySelector(".mermaid-diagram svg")).not.toBeNull();
  });

  it("renders an equal second diagram of one document anew, so no two SVGs share an id", async () => {
    const definition = "flowchart TD\nTwice-->Shown";
    const stub = mermaidStub();
    await renderWithMermaid(diagram(definition), stub);

    await renderWithMermaid(diagram(definition) + diagram(definition), stub);

    const ids = Array.from(documentRoot().querySelectorAll(".mermaid-diagram svg"), (svg) => svg.id);
    expect(stub.render).toHaveBeenCalledTimes(2);
    expect(ids).toHaveLength(2);
    expect(new Set(ids).size).toBe(2);
  });
});

describe("Appearance changes", () => {
  it("replaces themed SVGs for the host's explicit appearance while preserving diagram viewports", async () => {
    const stub = mermaidStub();
    document.documentElement.dataset["appearance"] = "light";
    await renderWithMermaid(diagram("flowchart TD\nTheme-->Changes"), stub);
    const container = documentRoot().querySelector(".mermaid-diagram");
    const viewport = container?.querySelector(".diagram-viewport");
    const svg = container?.querySelector("svg");
    expect(container?.getAttribute("data-peer-spec-appearance")).toBe("light");
    document.documentElement.dataset["appearance"] = "dark";
    await vi.waitFor(() => {
      expect(container?.getAttribute("data-peer-spec-appearance")).toBe("dark");
    });
    expect(stub.initialize).toHaveBeenLastCalledWith(expect.objectContaining({ theme: "dark" }));
    expect(container?.querySelector("svg")).not.toBe(svg);
    expect(documentRoot().querySelector(".mermaid-diagram")).toBe(container);
    expect(container?.querySelector(".diagram-viewport")).toBe(viewport);
    document.documentElement.dataset["appearance"] = "light";
    await vi.waitFor(() => {
      expect(container?.getAttribute("data-peer-spec-appearance")).toBe("light");
    });
    expect(stub.initialize).toHaveBeenLastCalledWith(expect.objectContaining({ theme: "base" }));
  });
});

describe("Source blocks after a new render", () => {
  const paragraphs = (spans: number[]) =>
    "\n" +
    spans
      .map((span) => `<p id="block-${String(span)}"><span data-ps-source="${String(span)}">Text</span></p>`)
      .join("");

  it("focuses the block that now holds a discussion's span, not the one that held it before", async () => {
    await rendererWindow.peerSpecRender(paragraphs([0, 1, 2]), "blocks-1", {});
    rendererWindow.peerSpecSetDiscussionMarkers({ marker: 2 }, "blocks-1");
    rendererWindow.peerSpecSetFocusedDiscussion("marker");
    expect(documentRoot().querySelector(".discussion-source-focused")?.id).toBe("block-2");

    await rendererWindow.peerSpecRender(
      '\n<h2 id="moved"><span data-ps-source="2">Moved</span></h2>' + paragraphs([0, 1]),
      "blocks-2",
      { marker: 2 },
    );
    rendererWindow.peerSpecSetFocusedDiscussion("marker");

    expect(documentRoot().querySelectorAll(".discussion-source-focused")).toHaveLength(1);
    expect(documentRoot().querySelector(".discussion-source-focused")?.id).toBe("moved");
    expect(documentRoot().querySelectorAll(".discussion-marker")).toHaveLength(1);
  });
});

// Uses the real capture-phase handlers; Mermaid's failure is local and makes no provider call.
describe("diagram repair actions", () => {
  it.each(["chat", "own_agent"])("keeps repair click and Enter out of %s targeting", async (mode) => {
    const post = vi.fn();
    rendererWindow.peerSpecHost = { post };
    const stub = mermaidStub();
    stub.render.mockRejectedValue(new Error("Unexpected end of diagram"));
    await renderWithMermaid(diagram("flowchart TD\nBroken["), stub);
    const repair = documentRoot().querySelector<HTMLButtonElement>(".diagram-repair-control");
    expect(repair).not.toBeNull();
    rendererWindow.peerSpecSetPointerMode(mode);
    repair
      ?.querySelector("path")
      ?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(post).toHaveBeenCalledWith("repairDiagram", {
      generation: "generation",
      sourceSpan: 0,
      error: "Mermaid could not render this diagram: Unexpected end of diagram",
    });
    expect(post.mock.calls.filter(([name]) => name === "commentTarget")).toEqual([]);
    const enter = new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true });
    repair?.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(false);
    // Space/Enter's native button activation is a click too.
    repair?.click();
    expect(post.mock.calls.filter(([name]) => name === "repairDiagram")).toHaveLength(2);
    expect(post.mock.calls.filter(([name]) => name === "commentTarget")).toEqual([]);
    documentRoot()
      .querySelector(".diagram-notice-title")
      ?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(post.mock.calls.filter(([name]) => name === "commentTarget")).toHaveLength(1);
    rendererWindow.peerSpecSetPointerMode(null);
  });
});

/** An element that the rendered document must contain for these interactions. */
function renderedElement(selector: string): HTMLElement {
  const element = documentRoot().querySelector<HTMLElement>(selector);
  if (element === null) throw new Error(`Missing rendered element: ${selector}`);
  return element;
}

function documentSelection(): Selection {
  const selection = window.getSelection();
  if (selection === null) throw new Error("The document has no selection.");
  return selection;
}

describe("Attached code blocks and shared passages", () => {
  it("tints a whole code block as a block and opens a chooser for its discussions", async () => {
    rendererWindow.peerSpecSetPointerMode(null);
    await render('<pre data-ps-source="0"><code>let first = 1;\nlet second = 2;</code></pre>');
    const code = renderedElement("pre");
    const range = { startSpan: 0, startOffset: 0, endSpan: 0, endOffset: code.textContent.length };
    const post = vi.fn();
    Reflect.set(rendererWindow.peerSpecHost as object, "post", post);
    rendererWindow.peerSpecSetDiscussionPins(
      [
        { markerID: "first", range, label: "First question", initials: null, color: null, state: "open" },
        { markerID: "second", range, label: "Second question", initials: null, color: null, state: "open" },
      ],
      "generation",
    );
    expect(code.classList.contains("discussion-anchor-element")).toBe(true);
    expect(code.querySelector(".discussion-pin-space")).toBeNull();
    const pin = renderedElement(".discussion-pin");
    pin.click();
    const menu = renderedElement('[role="menu"]');
    expect(menu.textContent).toContain("First question");
    expect(menu.textContent).toContain("Second question");
    expect(post.mock.calls.filter(([name]) => name === "discussionMarker")).toEqual([]);
    menu.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
    expect(document.activeElement?.textContent).toBe("Second question");
    (document.activeElement as HTMLButtonElement).click();
    expect(post).toHaveBeenCalledWith("discussionMarker", expect.objectContaining({ markerIDs: ["second"] }));
    expect(documentRoot().querySelector('[role="menu"]')).toBeNull();

    code.click();
    expect(documentRoot().querySelector('[role="menu"]')).not.toBeNull();
    renderedElement('[role="menu"]').dispatchEvent(
      new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
    );
    expect(documentRoot().querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(pin);
    pin.click();
    renderedElement('[role="menu"]').dispatchEvent(
      new KeyboardEvent("keydown", { key: "Tab", bubbles: true, cancelable: true }),
    );
    expect(documentRoot().querySelector('[role="menu"]')).toBeNull();
    expect(pin.hasAttribute("aria-expanded")).toBe(false);
  });

  it("comments on a fully selected code block as an element", async () => {
    await render('<pre data-ps-source="0"><code>let first = 1;</code></pre>');
    rendererWindow.peerSpecSetPointerMode(null);
    const code = renderedElement("pre");
    const range = document.createRange();
    range.selectNodeContents(code);
    documentSelection().removeAllRanges();
    documentSelection().addRange(range);
    const post = vi.fn();
    Reflect.set(rendererWindow.peerSpecHost as object, "post", post);
    code.dispatchEvent(new KeyboardEvent("keydown", { key: "c", bubbles: true, cancelable: true }));
    expect(post).toHaveBeenCalledWith(
      "commentTarget",
      expect.objectContaining({
        kind: "element",
        selection: { startSpan: 0, startOffset: 0, endSpan: 0, endOffset: code.textContent.length },
      }),
    );
    expect(documentSelection().isCollapsed).toBe(true);
  });

  it("keeps a partial code passage as a text range", async () => {
    await render('<pre data-ps-source="0"><code>let first = 1;</code></pre>');
    rendererWindow.peerSpecSetDiscussionPins(
      [
        {
          markerID: "partial",
          range: { startSpan: 0, startOffset: 4, endSpan: 0, endOffset: 9 },
          label: "Variable",
          initials: null,
          color: null,
          state: "open",
        },
      ],
      "generation",
    );
    expect(renderedElement("pre").classList.contains("discussion-anchor-element")).toBe(false);
    expect(documentRoot().querySelector(".discussion-pin-space")).not.toBeNull();
  });
});

describe("Discussion tether", () => {
  it("reports the pin holding the open discussion only while the host asked for the tether", async () => {
    // Under happy-dom DOMPurify unwraps the first node of the markup, so a line break takes that place.
    await rendererWindow.peerSpecRender(
      `\n<p data-ps-source="0">A first passage and more text.</p>`,
      "generation",
      { first: 0, second: 0 },
    );
    const range = { startSpan: 0, startOffset: 2, endSpan: 0, endOffset: 7 };
    rendererWindow.peerSpecSetDiscussionPins(
      [
        { markerID: "first", range, label: "First", initials: null, color: null, state: "open" },
        { markerID: "second", range, label: "Second", initials: null, color: null, state: "draft" },
      ],
      "generation",
    );
    const post = vi.fn();
    Reflect.set(rendererWindow.peerSpecHost as object, "post", post);
    const placements = () =>
      post.mock.calls.flatMap(([name, payload]) =>
        name === "focusedDiscussionPlacement" ? [payload as { markerID: string; pin: unknown }] : [],
      );

    rendererWindow.peerSpecSetFocusedDiscussion("second");
    await vi.waitFor(() => {
      expect(placements().at(-1)).toMatchObject({ markerID: "second", pin: null });
    });

    // The stacked pin holds the open discussion: its square is reported with the column's edge.
    expect(rendererWindow.peerSpecSetDiscussionTether(true)).toBe(true);
    await vi.waitFor(() => {
      expect(placements().at(-1)).toMatchObject({
        markerID: "second",
        pin: { width: 20, height: 20, columnRight: expect.any(Number) as number },
      });
    });

    // Resolved: no pin holds the open discussion any more, and the report says so.
    rendererWindow.peerSpecSetDiscussionPins(
      [{ markerID: "first", range, label: "First", initials: null, color: null, state: "open" }],
      "generation",
    );
    await vi.waitFor(() => {
      expect(placements().at(-1)).toMatchObject({ markerID: "second", pin: null });
    });

    // Off: the open pin is not measured, whatever is open.
    rendererWindow.peerSpecSetDiscussionTether(false);
    rendererWindow.peerSpecSetFocusedDiscussion("first");
    await vi.waitFor(() => {
      expect(placements().at(-1)).toMatchObject({ markerID: "first" });
    });
    expect(placements().filter((placement) => placement.markerID === "first")).toEqual(
      expect.arrayContaining([expect.objectContaining({ pin: null })]),
    );
    expect(
      placements().filter((placement) => placement.markerID === "first" && placement.pin !== null),
    ).toEqual([]);
    rendererWindow.peerSpecSetFocusedDiscussion(null);
  });
});

describe("Copy controls", () => {
  it("offers Copy on every code block and transcript message, and says Copied only once the host copied", async () => {
    const post = vi.fn();
    const bridgePost = rendererWindow.peerSpecPostToHost;
    rendererWindow.peerSpecPostToHost = post;
    try {
      const instant = new Date(Date.now() - 5 * 60_000).toISOString();
      const markup =
        '<pre data-ps-source="0"><code>let answer = 42;</code></pre>' +
        '<section class="discussion-transcript"><article id="message-m1" class="discussion-message is-own">' +
        '<div class="discussion-bubble"><div class="discussion-message-body"><p>Hi</p></div></div>' +
        `<div class="discussion-message-actions"><time class="discussion-message-time" datetime="${instant}" title="Full"></time><span class="discussion-instructions">Instructions sent</span></div>` +
        "</article></section>";
      await render(markup);
      // The time reads relative to now once the message's row shows; the button adds no text to the block it copies.
      expect(renderedElement("time.discussion-message-time").textContent).toBe("");
      renderedElement("article").dispatchEvent(new Event("pointerenter"));
      expect(renderedElement("time.discussion-message-time").textContent).toBe("5 minutes ago");
      // Resting on the time shows the full date and time; leaving it reads relative again.
      renderedElement("time.discussion-message-time").dispatchEvent(new Event("pointerenter"));
      expect(renderedElement("time.discussion-message-time").textContent).toBe("Full");
      renderedElement("time.discussion-message-time").dispatchEvent(new Event("pointerleave"));
      expect(renderedElement("time.discussion-message-time").textContent).toBe("5 minutes ago");
      // A render words the message whose row showed last at once, as the pointer may rest on it.
      await render(markup);
      expect(renderedElement("time.discussion-message-time").textContent).toBe("5 minutes ago");
      expect(renderedElement("pre").textContent).toBe("let answer = 42;");

      const code = renderedElement("pre > .code-copy-control");
      code.click();
      expect(post).toHaveBeenCalledWith("copyCode", {
        generation: "generation",
        copyID: 1,
        text: "let answer = 42;",
      });
      expect(code.dataset.peerSpecCopy).toBeUndefined();
      expect(rendererWindow.peerSpecCopyFinished(1, true)).toBe(true);
      expect(code.dataset.peerSpecCopy).toBe("copied");
      expect(code.getAttribute("aria-label")).toBe("Copied");

      const message = renderedElement(".discussion-message-actions > .message-copy-control");
      message.click();
      expect(post).toHaveBeenCalledWith("copyMessage", {
        generation: "generation",
        copyID: 2,
        messageID: "m1",
      });
      const instructions = renderedElement(".discussion-message-actions > .message-control");
      expect(instructions.previousElementSibling).toBe(message);
      expect(instructions.textContent).toBe("");
      expect(instructions.getAttribute("aria-label")).toBe("Instructions sent");
      expect(instructions.getAttribute("title")).toBe("Instructions sent");
      expect(instructions.querySelector('svg[aria-hidden="true"]')).not.toBeNull();
      instructions.click();
      expect(post).toHaveBeenCalledWith("showInstructions", { generation: "generation", messageID: "m1" });
      rendererWindow.peerSpecCopyFinished(2, false);
      expect(message.dataset.peerSpecCopy).toBe("failed");
      // An answer to no pending request changes nothing.
      expect(rendererWindow.peerSpecCopyFinished(2, true)).toBe(false);
    } finally {
      rendererWindow.peerSpecPostToHost = bridgePost;
    }
  });
});

describe("Forks", () => {
  it("asks the host to fork from an answer and to open the discussion a fork came from", async () => {
    const post = vi.fn();
    const bridgePost = rendererWindow.peerSpecPostToHost;
    rendererWindow.peerSpecPostToHost = post;
    try {
      await render(
        '<section class="discussion-transcript"><article id="message-m1" class="discussion-message is-agent" tabindex="0">' +
          '<div class="discussion-bubble"><div class="discussion-message-body"><p class="discussion-fork-origin">' +
          '<span class="discussion-fork-source">Posed by a message</span></p></div></div>' +
          '<div class="discussion-message-actions"><span class="discussion-fork">Fork from here</span></div></article>' +
          '<p class="discussion-fork-origin"><span>Forked from</span><span class="discussion-fork-source">Ledger</span></p></section>',
      );
      const fork = renderedElement(".discussion-message-actions > .message-control");
      expect(fork.getAttribute("aria-label")).toBe("Fork from here");
      fork.click();
      expect(post).toHaveBeenCalledWith("forkFromMessage", { generation: "generation", messageID: "m1" });
      expect(renderedElement(".discussion-message-body").querySelector("button")).toBeNull();
      const source = renderedElement(".discussion-transcript > .discussion-fork-origin > button");
      expect(source.textContent).toBe("Ledger");
      source.click();
      expect(post).toHaveBeenCalledWith("openForkSource", { generation: "generation" });
    } finally {
      rendererWindow.peerSpecPostToHost = bridgePost;
    }
  });
});

describe("Options", () => {
  it("offers the main agent's cards also after the second agent wrote, and never the second agent's", async () => {
    const answer = (id: string, second: boolean) =>
      `<article id="message-${id}" class="discussion-message ${second ? "is-person is-second" : "is-agent is-own"}"><div class="discussion-bubble">` +
      '<div class="discussion-message-body"><div class="peer-options" data-ps-options="single"><p class="peer-options-question">Which?</p>' +
      '<div class="peer-options-cards"><div class="peer-option" data-ps-option="0">One</div></div></div></div></div></article>';
    const open = () =>
      [...documentRoot().querySelectorAll(".peer-options.is-open")].map(
        (block) => block.closest("article")?.id,
      );
    await render(
      `<section class="discussion-transcript">${answer("m1", false)}${answer("g1", true)}</section>`,
    );
    expect(open()).toEqual(["message-m1"]);
    await render(
      `<section class="discussion-transcript">${answer("m1", false)}${answer("m2", false)}</section>`,
    );
    expect(open()).toEqual(["message-m2"]);
  });
});

describe("Failed agent turn", () => {
  it("offers the second agent's failure actions too", async () => {
    const failed = {
      runId: "run-2",
      work: workLineModel("Failed", null, 0, "", "Out of credit."),
      actions: ["retry", "dismiss"] as const,
    };
    const markup = transcriptMarkup([], new Map(), new Map(), false, {
      working: null,
      second: { provider: "claude", model_id: "opus" },
      secondFailed: failed,
      secondFailedReading: true,
    });
    await render(markup);
    const buttons = [...documentRoot().querySelectorAll("button.discussion-work-action")];
    expect(buttons.map((button) => button.textContent)).toEqual(["Retry", "Dismiss"]);
  });

  it("keeps the failure reason inline and turns its actions into buttons that ask the host", async () => {
    const post = vi.fn();
    const bridgePost = rendererWindow.peerSpecPostToHost;
    rendererWindow.peerSpecPostToHost = post;
    try {
      const markup = transcriptMarkup([], new Map(), new Map(), false, {
        working: {
          runId: "run-1",
          work: workLineModel("Failed", null, 0, "", "Codex could not authenticate."),
          actions: ["retry", "openSettings", "dismiss"],
        },
      });
      await rendererWindow.peerSpecRender(
        `
${markup}`,
        "generation",
        {},
      );
      const work = renderedElement(".discussion-work.is-failed");
      const status = renderedElement(".discussion-work-status");
      expect(status.textContent).toBe("Failed");
      expect(status.matches("[role=button], [tabindex], [aria-expanded]")).toBe(false);
      expect(work.querySelector(".work-failure")?.closest("details")).toBeNull();
      expect(renderedElement("li.work-failure > p.work-text").textContent).toBe(
        "Codex could not authenticate.",
      );
      const buttons = [
        ...documentRoot().querySelectorAll<HTMLButtonElement>("button.discussion-work-action"),
      ];
      expect(buttons.map((button) => button.textContent)).toEqual(["Retry", "Open settings", "Dismiss"]);
      expect(documentRoot().querySelector("span.discussion-work-action")).toBeNull();
      buttons.forEach((button) => {
        button.click();
      });
      expect(
        post.mock.calls.filter(([name]) => name === "runFailureAction").map((call): unknown => call[1]),
      ).toEqual(
        ["retry", "openSettings", "dismiss"].map((action) => ({
          generation: "generation",
          runID: "run-1",
          action,
        })),
      );
      status.click();
      await rendererWindow.peerSpecRender(
        `
${markup}`,
        "generation",
        {},
        true,
      );
      expect(renderedElement("li.work-failure > p.work-text").textContent).toBe(
        "Codex could not authenticate.",
      );
      expect(documentRoot().querySelectorAll("button.discussion-work-action")).toHaveLength(3);
    } finally {
      rendererWindow.peerSpecPostToHost = bridgePost;
    }
  });
});
