// @vitest-environment happy-dom
/**
 * The renderer's attachment tiles and file chips of a transcript message: content carries no buttons, so the
 * renderer makes real buttons of the markup the host emits, and only of the attachments block of a message. A
 * click names the message and the attachment's digest; a picture reserves its space from the recorded size and
 * shows its name on the tile when its bytes did not arrive.
 */
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import purifySource from "../../../../vendor/renderer/vendor/dompurify.js?raw";
import viewportSource from "../../../../renderer/diagram-viewport.js?raw";
import bridgeSource from "../../../../renderer/host-bridge.js?raw";
import rendererSource from "../../../../renderer/renderer.js?raw";
import rendererProtocol from "../../../../renderer/protocol.json";
import type { Attachment } from "../../generated/bindings";
import { attachmentsMarkup } from "../discussions/transcriptMarkup";

type RendererWindow = Window & {
  peerSpecProtocol?: unknown;
  peerSpecHost?: unknown;
  peerSpecRender: (markup: string, generation: string, markers: object) => Promise<unknown>;
};

const rendererWindow = window as unknown as RendererWindow;
const post = vi.fn();

beforeAll(() => {
  document.body.innerHTML = '<main id="document"></main>';
  rendererWindow.peerSpecProtocol = rendererProtocol;
  rendererWindow.peerSpecHost = {
    post,
    assetURL: () => "asset:",
    attachmentURL: ({ digest }: { digest: string }) => `attachment:${digest}`,
    documentURL: () => "document:",
    citationURL: () => "citation:",
  };
  (0, eval)(purifySource);
  (0, eval)(bridgeSource);
  (0, eval)(viewportSource);
  (0, eval)(rendererSource);
});

afterEach(async () => {
  await rendererWindow.peerSpecRender("", "empty", {});
  post.mockClear();
});

const picture: Attachment = {
  id: "a1",
  name: "shot.png",
  media_type: "image/png",
  bytes: 1000,
  width: 640,
  height: 400,
  digest: "ab".repeat(32),
};
const notes: Attachment = {
  id: "f1",
  name: "notes.txt",
  media_type: "text/plain",
  bytes: 2000,
  width: null,
  height: null,
  digest: "cd".repeat(32),
};
const lookalike = `<span class="attachment-file" data-ps-attachment="${"ef".repeat(32)}" aria-label="Open x">x</span>`;
const transcript = (attachments: readonly Attachment[], text = "") =>
  `\n<section class="discussion-transcript"><article id="message-m1" class="discussion-message is-own">` +
  `${attachmentsMarkup(attachments)}<div class="discussion-bubble"><div class="discussion-message-body">${text}</div></div></article></section>`;

describe("a transcript message's attachments", () => {
  it("makes buttons of the tiles and chips that name the message and the file when chosen", async () => {
    await rendererWindow.peerSpecRender(transcript([picture, notes], lookalike), "g1", {});
    const buttons = [
      ...document.querySelectorAll<HTMLButtonElement>("button.attachment-image, button.attachment-file"),
    ];
    expect(buttons.map((button) => button.className)).toEqual(["attachment-image", "attachment-file"]);
    expect(buttons[0]?.getAttribute("aria-label")).toBe("Preview shot.png");
    expect(buttons[1]?.querySelector(".attachment-glyph svg")).not.toBeNull();

    buttons[0]?.click();
    buttons[1]?.click();
    expect(post.mock.calls).toEqual([
      ["openAttachment", { generation: "g1", messageID: "m1", digest: picture.digest }],
      ["openAttachment", { generation: "g1", messageID: "m1", digest: notes.digest }],
    ]);

    // The same markup in the message's text is not an attachment.
    const forged = document.querySelector<HTMLElement>(".discussion-bubble .attachment-file");
    expect(forged?.tagName).toBe("SPAN");
    forged?.click();
    expect(post).toHaveBeenCalledTimes(2);
  });

  it("reserves a lone picture's space from its recorded size and loads it lazily", async () => {
    await rendererWindow.peerSpecRender(transcript([picture]), "g2", {});
    const image = document.querySelector<HTMLImageElement>(".attachment-image img");
    expect(image?.getAttribute("width")).toBe("240");
    expect(image?.getAttribute("height")).toBe("150");
    expect(image?.getAttribute("src")).toBe(`attachment:${picture.digest}`);
    expect(image?.loading).toBe("lazy");
  });

  it("shows the name on the tile of a picture that did not load", async () => {
    await rendererWindow.peerSpecRender(transcript([picture]), "g3", {});
    document.querySelector(".attachment-image img")?.dispatchEvent(new Event("error"));
    const tile = document.querySelector(".attachment-image");
    expect(tile?.classList.contains("is-failed")).toBe(true);
    expect(tile?.querySelector(".attachment-fallback")?.textContent).toBe("shot.png");
  });
});
