import type { Message } from "../../generated/bindings";
import { authorName } from "./discussionModel";

/**
 * The markup of a discussion transcript for the content surface (design §7.3: all messages of a
 * discussion in one surface, not one web view per message). Each message's body is the markup
 * the core rendered; this adds only the header the renderer's transcript styles expect (author
 * and time). The renderer sanitizes the whole markup again.
 */

const escapes: Readonly<Record<string, string>> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
};

function escapeText(text: string): string {
  return text.replace(/[&<>"]/g, (character) => escapes[character] ?? character);
}

/** The short local time of a recorded instant, and its full date and time for the tooltip. */
export function messageTimes(recordedAt: string): { short: string; full: string } {
  const instant = new Date(recordedAt);
  if (Number.isNaN(instant.getTime())) {
    return { short: "", full: "" };
  }
  return {
    short: instant.toLocaleTimeString(undefined, { timeStyle: "short" }),
    full: instant.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "long" }),
  };
}

function messageMarkup(message: Message): string {
  const author = authorName(message.author);
  const model = message.author === "LocalHuman" ? "" : ` (${message.author.Provider.model})`;
  const times = messageTimes(message.recorded_at);
  return (
    `<article class="discussion-message"><header>` +
    `<span class="discussion-avatar" title="${escapeText(author + model)}">${escapeText(author.charAt(0))}</span>` +
    `<strong>${escapeText(author)}</strong>` +
    `<span class="discussion-message-time" title="${escapeText(times.full)}">${escapeText(times.short)}</span>` +
    `</header><div class="discussion-message-body">${message.html}</div></article>`
  );
}

/** The transcript of `messages` in their given (submission) order. */
export function transcriptMarkup(messages: ReadonlyArray<Message>): string {
  return `<section class="discussion-transcript">${messages.map(messageMarkup).join("")}</section>`;
}
