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

function sameLocalDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

/**
 * The short local label of a recorded instant, and its full date and time for the tooltip. A
 * message from today shows its time only ("14:05"); one from yesterday adds "Yesterday", an older
 * one its date ("3 Oct 14:05"), with the year when it is not this year, so a discussion that
 * spans days reads unambiguously. `now` is the current instant.
 */
export function messageTimes(recordedAt: string, now: Date = new Date()): { short: string; full: string } {
  const instant = new Date(recordedAt);
  if (Number.isNaN(instant.getTime())) {
    return { short: "", full: "" };
  }
  const time = instant.toLocaleTimeString(undefined, { timeStyle: "short" });
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  let day: string;
  if (sameLocalDay(instant, now)) {
    day = "";
  } else if (sameLocalDay(instant, yesterday)) {
    const word = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" }).format(-1, "day");
    day = word.charAt(0).toLocaleUpperCase() + word.slice(1);
  } else {
    day = instant.toLocaleDateString(undefined, {
      day: "numeric",
      month: "short",
      ...(instant.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
    });
  }
  return {
    short: day === "" ? time : `${day} ${time}`,
    full: instant.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "long" }),
  };
}

function messageMarkup(message: Message, now: Date): string {
  const author = authorName(message.author);
  const model = message.author === "LocalHuman" ? "" : ` (${message.author.Provider.model})`;
  const times = messageTimes(message.recorded_at, now);
  return (
    `<article class="discussion-message"><header>` +
    `<span class="discussion-avatar" title="${escapeText(author + model)}">${escapeText(author.charAt(0))}</span>` +
    `<strong>${escapeText(author)}</strong>` +
    `<span class="discussion-message-time" title="${escapeText(times.full)}">${escapeText(times.short)}</span>` +
    `</header><div class="discussion-message-body">${message.html}</div></article>`
  );
}

/**
 * The transcript of `messages` in their given (submission) order; `now` decides which messages are
 * from today or yesterday (see {@link messageTimes}).
 */
export function transcriptMarkup(messages: ReadonlyArray<Message>, now: Date = new Date()): string {
  const articles = messages.map((message) => messageMarkup(message, now)).join("");
  return `<section class="discussion-transcript">${articles}</section>`;
}
