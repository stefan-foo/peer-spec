// @vitest-environment happy-dom
/**
 * The shared renderer's part of replying to a message excerpt and of side chats (SPEC-033): it reports a selection
 * inside one posted message as `messageSelection` (and nothing for what cannot be quoted), keeps such a selection
 * through a render that keeps its message, shows the message a quote card names with the excerpt highlighted, and
 * turns side-chat links into controls that post `openSideChat`.
 */
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";

import purifySource from "../../../../vendor/renderer/vendor/dompurify.js?raw";
import viewportSource from "../../../../renderer/diagram-viewport.js?raw";
import bridgeSource from "../../../../renderer/host-bridge.js?raw";
import rendererSource from "../../../../renderer/renderer.js?raw";
import rendererProtocol from "../../../../renderer/protocol.json";
import { excerptRepliesMarkup, sideChatsMarkup } from "../discussions/transcriptMarkup";

type RendererWindow = Window & {
  peerSpecProtocol?: unknown;
  peerSpecHost?: unknown;
  peerSpecRender: (
    markup: string,
    generation: string,
    markers: object,
    preservePosition?: boolean,
  ) => Promise<unknown>;
  peerSpecRevealMessage: (messageID: string, excerpt: string | null) => boolean;
};

const rendererWindow = window as unknown as RendererWindow;
const post = vi.fn();
const highlights = () =>
  (globalThis as unknown as { CSS: { highlights: Map<string, unknown> } }).CSS.highlights;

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
  // The engine under test has no custom highlights; the renderer needs only a registry and a highlight of ranges.
  vi.stubGlobal("CSS", { escape: CSS.escape.bind(CSS), highlights: new Map() });
  vi.stubGlobal(
    "Highlight",
    class {
      ranges: Range[];
      constructor(...ranges: Range[]) {
        this.ranges = ranges;
      }
    },
  );
  (0, eval)(purifySource);
  (0, eval)(bridgeSource);
  (0, eval)(viewportSource);
  (0, eval)(rendererSource);
});

afterEach(async () => {
  window.getSelection()?.removeAllRanges();
  await rendererWindow.peerSpecRender("", "empty", {});
  highlights().clear();
  post.mockClear();
});

const article = (id: string, body: string) =>
  `<article id="message-${id}" class="discussion-message is-agent"><div class="discussion-bubble">` +
  `<header><strong>Agent</strong></header><div class="discussion-message-body">${body}</div></div>` +
  `<div class="discussion-message-actions"></div></article>`;
const transcript = (...articles: string[]) =>
  `\n<section class="discussion-transcript">${articles.join("")}</section>`;
const workOf = (...steps: string[]) =>
  `<div class="discussion-work" id="work-m1"><ol class="discussion-work-steps">${steps.join("")}</ol></div>`;
const thought = '<li class="work-thought"><p class="work-text">Read the fixtures</p></li>';
const commentary = (text: string) =>
  `<li class="work-commentary"><div class="work-text"><ul><li>${text}</li></ul></div></li>`;
const work = workOf(thought);

const textOf = (selector: string): Text => {
  const text = document.querySelector(selector)?.firstChild;
  if (!(text instanceof Text)) throw new Error(`${selector} has no text`);
  return text;
};

const nextFrame = () =>
  new Promise<void>((resolve) => {
    requestAnimationFrame(() => {
      resolve();
    });
  });

/** Selects from `start` to `end` as the person's drag would and lets the renderer see the change. */
async function select(start: [Node, number], end: [Node, number]): Promise<void> {
  const range = document.createRange();
  range.setStart(...start);
  range.setEnd(...end);
  window.getSelection()?.removeAllRanges();
  window.getSelection()?.addRange(range);
  document.dispatchEvent(new Event("selectionchange"));
  await nextFrame();
}

const selections = () =>
  post.mock.calls
    .filter(([name]) => name === "messageSelection")
    .map(([, payload]) => payload as Record<string, unknown>);

describe("selecting text in a posted message", () => {
  it("reports the message and the excerpt with white space collapsed, then clears it", async () => {
    await rendererWindow.peerSpecRender(
      transcript(
        article("m1", "<p>The failure   is\nbuilds_home_and_demo, which needs the cache.</p>"),
        article("m2", "<p>Other</p>"),
      ),
      "g1",
      {},
    );
    const text = textOf("#message-m1 p");
    await select([text, 4], [text, 38]);
    expect(selections()).toEqual([
      expect.objectContaining({
        generation: "g1",
        messageID: "m1",
        excerpt: "failure is builds_home_and_demo,",
        tooLong: false,
      }),
    ]);

    post.mockClear();
    window.getSelection()?.collapseToStart();
    document.dispatchEvent(new Event("selectionchange"));
    await nextFrame();
    expect(selections()).toEqual([
      { generation: "g1", messageID: null, excerpt: null, tooLong: false, geometry: null },
    ]);
  });

  it("reports nothing for a selection that crosses messages, or for one that never was in a message body", async () => {
    await rendererWindow.peerSpecRender(
      transcript(article("m1", "<p>First message</p>"), article("m2", "<p>Second message</p>")),
      "g1",
      {},
    );
    await select([textOf("#message-m1 p"), 2], [textOf("#message-m2 p"), 6]);
    const name = textOf("#message-m1 header strong");
    await select([name, 0], [name, 3]);
    expect(selections()).toEqual([]);
  });

  it("excludes reported work, quote cards and side-chat links, even when the range merely reaches into them", async () => {
    const replies = excerptRepliesMarkup([
      { source_message_id: "m0", excerpt: "quoted text", note: "a note", source_withdrawn: false },
    ]);
    const links = sideChatsMarkup("m1", [{ conversation_id: "c9", title: "Cache", needs_you: false }]);
    await rendererWindow.peerSpecRender(
      transcript(article("m1", `${work}${replies}<p class="said">Message text here</p>${links}`)),
      "g1",
      {},
    );
    const text = textOf("#message-m1 p.said");
    // Text of the message alone is quotable; the same range stretched into an excluded block is not.
    await select([text, 0], [text, 7]);
    expect(selections()).toHaveLength(1);
    post.mockClear();

    const cases: [Node, number, Node, number][] = [
      [textOf(".discussion-work p"), 0, textOf(".discussion-work p"), 4],
      [textOf(".quote-excerpt"), 0, textOf(".quote-excerpt"), 5],
      [textOf(".discussion-quote-note"), 0, text, 7],
      [text, 0, textOf(".side-chat-title"), 4],
    ];
    for (const [startNode, startOffset, endNode, endOffset] of cases) {
      await select([startNode, startOffset], [endNode, endOffset]);
    }
    // The first excluded selection clears the earlier one; the others have nothing left to clear.
    expect(selections()).toEqual([
      { generation: "g1", messageID: null, excerpt: null, tooLong: false, geometry: null },
    ]);
  });

  it("reports a triple-clicked last block, whose range ends at the start of the hover row or the next step", async () => {
    await rendererWindow.peerSpecRender(
      transcript(
        article("m1", `${workOf(commentary("Only seven lines"), thought)}<p class="said">Done.</p>`),
      ),
      "g1",
      {},
    );
    const row = document.querySelector("#message-m1 .discussion-message-actions");
    const step = document.querySelector(".work-thought");
    if (row === null || step === null) throw new Error("the transcript has no hover row or step");
    await select([textOf("#message-m1 p.said"), 0], [row, 0]);
    await select([textOf(".work-commentary li"), 0], [step, 0]);
    expect(selections().map(({ messageID, excerpt }) => ({ messageID, excerpt }))).toEqual([
      { messageID: "m1", excerpt: "Done." },
      { messageID: "m1", excerpt: "Only seven lines" },
    ]);
  });

  it("reports the agent's commentary between its activity, but not a range that reaches into the activity", async () => {
    await rendererWindow.peerSpecRender(
      transcript(
        article("m1", `${workOf(commentary("Only seven lines exist"), thought)}<p class="said">Done.</p>`),
      ),
      "g1",
      {},
    );
    const text = textOf(".work-commentary li");
    await select([text, 5], [text, 16]);
    expect(selections()).toEqual([expect.objectContaining({ messageID: "m1", excerpt: "seven lines" })]);

    post.mockClear();
    await select([text, 5], [textOf("#message-m1 p.said"), 4]);
    expect(selections()).toEqual([
      { generation: "g1", messageID: null, excerpt: null, tooLong: false, geometry: null },
    ]);
  });

  it("reports a selection over the limit as too long, without its text", async () => {
    const long = "word ".repeat(1000);
    await rendererWindow.peerSpecRender(transcript(article("m1", `<p>${long}</p>`)), "g1", {});
    const text = textOf("#message-m1 p");
    await select([text, 0], [text, 4001]);
    expect(selections()).toEqual([
      expect.objectContaining({ messageID: "m1", excerpt: null, tooLong: true }),
    ]);
    post.mockClear();
    await select([text, 0], [text, 3999]);
    expect(selections()).toEqual([
      expect.objectContaining({
        messageID: "m1",
        tooLong: false,
        excerpt: expect.stringMatching(/^word word/) as string,
      }),
    ]);
  });

  it("keeps the selection through a render that keeps its message and reports it for the new generation", async () => {
    await rendererWindow.peerSpecRender(transcript(article("m1", "<p>Keep this passage</p>")), "g1", {});
    await select([textOf("#message-m1 p"), 5], [textOf("#message-m1 p"), 17]);
    post.mockClear();

    await rendererWindow.peerSpecRender(
      transcript(article("m1", "<p>Keep this passage</p>"), article("m2", "<p>A streamed answer</p>")),
      "g2",
      {},
    );
    await nextFrame();
    expect(window.getSelection()?.toString()).toBe("this passage");
    expect(selections()).toEqual([
      expect.objectContaining({ generation: "g2", messageID: "m1", excerpt: "this passage" }),
    ]);
  });

  it("drops the selection when its message changed", async () => {
    await rendererWindow.peerSpecRender(transcript(article("m1", "<p>Keep this passage</p>")), "g1", {});
    await select([textOf("#message-m1 p"), 5], [textOf("#message-m1 p"), 17]);
    post.mockClear();

    await rendererWindow.peerSpecRender(
      transcript(article("m1", "<p>Something else entirely</p>")),
      "g2",
      {},
    );
    document.dispatchEvent(new Event("selectionchange"));
    await nextFrame();
    expect(selections()).toEqual([
      { generation: "g2", messageID: null, excerpt: null, tooLong: false, geometry: null },
    ]);
  });
});

describe("quote cards", () => {
  const sources = (note = "") =>
    transcript(
      article("m0", "<p>Intro.</p><p>The failure is builds_home_and_demo, which needs the cache.</p>"),
      article(
        "m1",
        excerptRepliesMarkup([
          { source_message_id: "m0", excerpt: "which   needs the cache", note, source_withdrawn: false },
          { source_message_id: "m0", excerpt: "text that is gone", note: "", source_withdrawn: false },
          { source_message_id: "m7", excerpt: "withdrawn words", note: "", source_withdrawn: true },
        ]) + "<p>And on CI?</p>",
      ),
    );

  it("makes a control of a card whose source is there, and none of a withdrawn one", async () => {
    await rendererWindow.peerSpecRender(sources(), "g1", {});
    const cards = [...document.querySelectorAll<HTMLElement>(".discussion-quote-card")];
    expect(cards.map((card) => card.getAttribute("role"))).toEqual(["button", "button", null]);
    expect(cards.map((card) => card.tabIndex)).toEqual([0, 0, -1]);
    expect(cards[2]?.textContent).toBe("withdrawn wordsMessage withdrawn");
  });

  it("highlights the excerpt in the source message when chosen with a click or Enter", async () => {
    await rendererWindow.peerSpecRender(sources(), "g1", {});
    const card = document.querySelector<HTMLElement>(".discussion-quote-card");
    card?.click();
    const highlight = highlights().get("revealed-excerpt") as { ranges: Range[] } | undefined;
    expect(highlight?.ranges.map((range) => range.toString())).toEqual(["which needs the cache"]);
    expect(document.querySelector(".cited-passage")).toBeNull();

    highlights().clear();
    card?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(highlights().has("revealed-excerpt")).toBe(true);
  });

  it("highlights an excerpt taken from the agent's commentary", async () => {
    await rendererWindow.peerSpecRender(
      transcript(article("m0", `${workOf(thought, commentary("Only seven lines exist"))}<p>Done.</p>`)),
      "g1",
      {},
    );
    expect(rendererWindow.peerSpecRevealMessage("m0", "seven lines")).toBe(true);
    const highlight = highlights().get("revealed-excerpt") as { ranges: Range[] } | undefined;
    expect(highlight?.ranges.map((range) => range.toString())).toEqual(["seven lines"]);
  });

  it("highlights the whole message when the excerpt is no longer found there, and nothing for an unknown message", async () => {
    await rendererWindow.peerSpecRender(sources(), "g1", {});
    document.querySelectorAll<HTMLElement>(".discussion-quote-card")[1]?.click();
    expect(highlights().size).toBe(0);
    expect(
      document.querySelector("#message-m0 > .discussion-bubble")?.classList.contains("cited-passage"),
    ).toBe(true);

    expect(rendererWindow.peerSpecRevealMessage("nobody", null)).toBe(false);
    expect(rendererWindow.peerSpecRevealMessage("m0", null)).toBe(true);
  });

  it("does not follow a card the person selected text of", async () => {
    await rendererWindow.peerSpecRender(sources(), "g1", {});
    const card = document.querySelector<HTMLElement>(".discussion-quote-card");
    const text = textOf(".quote-excerpt");
    await select([text, 0], [text, 5]);
    card?.click();
    expect(highlights().size).toBe(0);
  });
});

describe("side-chat links", () => {
  const links = (count: number) =>
    sideChatsMarkup(
      "m1",
      Array.from({ length: count }, (_, index) => ({
        conversation_id: `side-${String(index + 1)}`,
        title: `Chat ${String(index + 1)}`,
        needs_you: index === 0,
      })),
    );

  it("makes a button of each link that posts the side chat to open", async () => {
    await rendererWindow.peerSpecRender(transcript(article("m1", `<p>Parent</p>${links(5)}`)), "g1", {});
    const buttons = [...document.querySelectorAll<HTMLButtonElement>("button.discussion-side-chat")];
    expect(buttons).toHaveLength(5);
    expect(buttons[0]?.getAttribute("aria-label")).toBe("Side chat · Chat 1, needs you");
    expect(buttons[0]?.textContent).toBe("Side chat · Chat 1");
    expect(document.querySelector("span.discussion-side-chat")).toBeNull();

    buttons[4]?.click();
    expect(post.mock.calls).toEqual([["openSideChat", { generation: "g1", conversationID: "side-5" }]]);
  });

  it("keeps the rest of the side chats open through a render of the same transcript", async () => {
    const markup = transcript(article("m1", `<p>Parent</p>${links(5)}`));
    await rendererWindow.peerSpecRender(markup, "g1", {});
    const more = document.querySelector<HTMLDetailsElement>("details.discussion-side-chats-more");
    expect(more?.open).toBe(false);
    if (more) more.open = true;
    more?.dispatchEvent(new Event("toggle"));

    // Rendering again for the same transcript carries on where it was (`preservePosition`).
    await rendererWindow.peerSpecRender(markup, "g2", {}, true);
    expect(document.querySelector<HTMLDetailsElement>("details.discussion-side-chats-more")?.open).toBe(true);
  });
});
