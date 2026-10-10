// @vitest-environment happy-dom
/**
 * The shared renderer with a host that owns scrolling (`peerSpecHost.viewport`, as `hosts/tauri.js`
 * supplies it): every scroll the renderer makes reaches the host, and the frame itself never
 * scrolls or reserves room in its own viewport units. Happy-dom has no layout, so every rectangle is
 * empty; these tests check where scrolling goes, not the arithmetic of positions.
 */
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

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
    savedPosition?: { x: number; y: number } | null,
  ) => Promise<unknown>;
  peerSpecFocusDiscussion: (
    markerID: string,
    generationID: string,
    reveal: boolean,
    reserve: boolean,
  ) => boolean;
  peerSpecRevealAnchor: (anchor: string) => boolean;
  peerSpecSetInlineSlots: (
    slots: { id: string; spanIndex: number; height: number }[],
    generation: string,
  ) => Promise<boolean>;
};

const rendererWindow = window as unknown as RendererWindow;
const hostScrollTo = vi.fn<(x: number, y: number) => void>();
let windowScrollTo: ReturnType<typeof vi.spyOn>;

beforeAll(() => {
  document.body.innerHTML = '<main id="document"></main>';
  rendererWindow.peerSpecProtocol = rendererProtocol;
  rendererWindow.peerSpecHost = {
    post: () => undefined,
    assetURL: () => "asset:",
    documentURL: () => "document:",
    citationURL: () => "citation:",
    viewport: { offset: () => ({ x: 0, y: 1200 }), height: () => 700, scrollTo: hostScrollTo },
  };
  // The renderer scripts are classic scripts that publish globals, as in both hosts' documents.
  (0, eval)(purifySource);
  (0, eval)(bridgeSource);
  (0, eval)(viewportSource);
  (0, eval)(rendererSource);
});

beforeEach(() => {
  hostScrollTo.mockClear();
  windowScrollTo = vi.spyOn(window, "scrollTo").mockImplementation(() => undefined);
});

// Under happy-dom DOMPurify unwraps the first node of the markup, so a line break takes that place.
const markup = '\n<h2 id="md-goals" data-ps-source="0">Goals</h2><p data-ps-source="1">Text</p>';

describe("a renderer whose host owns scrolling", () => {
  it("keeps the live-refresh block anchor when inserting and removing inline slots", async () => {
    await rendererWindow.peerSpecRender(markup, "slots", {});
    const paragraph = document.querySelector("#document p");
    if (paragraph === null) throw new Error("Rendered paragraph missing.");
    const rect = vi.spyOn(paragraph, "getBoundingClientRect").mockImplementation(() => {
      const top = document.querySelector(".peer-spec-inline-slot") === null ? 100 : 180;
      return {
        x: 0,
        y: top,
        top,
        bottom: top + 40,
        left: 0,
        right: 300,
        width: 300,
        height: 40,
        toJSON: () => ({}),
      };
    });
    hostScrollTo.mockClear();
    expect(
      await rendererWindow.peerSpecSetInlineSlots([{ id: "actions", spanIndex: 0, height: 80 }], "slots"),
    ).toBe(true);
    expect(hostScrollTo).toHaveBeenLastCalledWith(0, 1280);
    expect(await rendererWindow.peerSpecSetInlineSlots([], "slots")).toBe(true);
    expect(hostScrollTo).toHaveBeenLastCalledWith(0, 1120);
    expect(
      await rendererWindow.peerSpecSetInlineSlots([{ id: "stale", spanIndex: 0, height: 80 }], "old"),
    ).toBe(false);
    expect(document.querySelector(".peer-spec-inline-slot")).toBeNull();
    rect.mockRestore();
  });
  it("asks the host to restore a saved reading position instead of scrolling the frame", async () => {
    await rendererWindow.peerSpecRender(markup, "g1", {}, false, { x: 0, y: 420 });

    expect(hostScrollTo).toHaveBeenCalledWith(0, 420);
    expect(windowScrollTo).not.toHaveBeenCalled();
  });

  it("keeps the place when the same document renders again, through the host", async () => {
    await rendererWindow.peerSpecRender(markup, "g2", {}, false, null);
    hostScrollTo.mockClear();

    await rendererWindow.peerSpecRender(markup, "g2", {}, true, null);

    expect(hostScrollTo).toHaveBeenCalledOnce();
    expect(windowScrollTo).not.toHaveBeenCalled();
  });

  it("reveals a heading and a discussion's block through the host, and reserves no room in the frame", async () => {
    await rendererWindow.peerSpecRender(markup, "g3", { d1: 1 }, false, null);
    hostScrollTo.mockClear();

    expect(rendererWindow.peerSpecRevealAnchor("md-goals")).toBe(true);
    expect(rendererWindow.peerSpecFocusDiscussion("d1", "g3", true, true)).toBe(true);

    expect(hostScrollTo).toHaveBeenCalledTimes(2);
    expect(document.getElementById("document")?.style.paddingBottom).toBe("");
  });
});
