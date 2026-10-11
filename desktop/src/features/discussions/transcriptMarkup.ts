import { calendarDaysBetween, shortDate, yesterdayWord } from "../../components/localTime";
import type { Message, MessageSync } from "../../generated/bindings";
import { authorLabel } from "./discussionModel";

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

const messageTime = new Intl.DateTimeFormat(undefined, { timeStyle: "short" });
const messageFullTime = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "long" });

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
  const time = messageTime.format(instant);
  const days = calendarDaysBetween(instant.getTime(), now.getTime());
  const day = days === 0 ? "" : days === 1 ? yesterdayWord() : shortDate(instant, now);
  return {
    short: day === "" ? time : `${day} ${time}`,
    full: messageFullTime.format(instant),
  };
}

/**
 * What a message of a joined specification says about its delivery to the host: "Sending…" until
 * the host confirmed it, "Not sent" when the host refused it. A confirmed message says nothing.
 */
export function syncText(sync: MessageSync): { text: string; title: string } | null {
  switch (sync) {
    case "Committed":
      return null;
    case "Pending":
      return { text: "Sending…", title: "Waiting for the host to confirm this message" };
    case "Rejected":
      return { text: "Not sent", title: "The host did not accept this message" };
  }
}

/**
 * The messages the person can send again: their own (or their own agent's) messages the host
 * refused ("Not sent"). Retry is offered for each under the transcript.
 */
export function unsentMessages(messages: ReadonlyArray<Message>): Message[] {
  return messages.filter((message) => message.sync === "Rejected" && message.person.is_self);
}

function messageMarkup(message: Message, now: Date): string {
  const author = authorLabel(message.author, message.person);
  const model = message.author === "LocalHuman" ? "" : ` (${message.author.Provider.model})`;
  const times = messageTimes(message.recorded_at, now);
  const sync = syncText(message.sync);
  const shownTime = sync === null ? times.short : `${times.short} · ${sync.text}`;
  const timeTitle = sync === null ? times.full : `${sync.title}. ${times.full}`;
  return (
    `<article class="discussion-message"><header>` +
    `<span class="discussion-avatar" title="${escapeText(author + model)}">${escapeText(author.charAt(0))}</span>` +
    `<strong>${escapeText(author)}</strong>` +
    `<span class="discussion-message-time" title="${escapeText(timeTitle)}">${escapeText(shownTime)}</span>` +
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
