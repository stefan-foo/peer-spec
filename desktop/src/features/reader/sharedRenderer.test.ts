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

type RenderResult = { generation: number; diagrams?: number; superseded?: boolean };
type MermaidStub = {
  initialize: (configuration: unknown) => void;
  render: (id: string, definition: string) => Promise<{ svg: string }>;
};
type RendererWindow = Window & {
  peerSpecProtocol?: unknown;
  peerSpecHost?: unknown;
  mermaid?: MermaidStub;
  peerSpecRender: (markup: string, generation: string, markers: object) => Promise<RenderResult>;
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
